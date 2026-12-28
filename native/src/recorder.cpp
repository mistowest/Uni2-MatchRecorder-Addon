#include "recorder.h"
#include "i18n.h"
#include "util.h"

extern "C" {
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/channel_layout.h>
#include <libavutil/imgutils.h>
#include <libavutil/mathematics.h>
#include <libavutil/opt.h>
#include <libswresample/swresample.h>
#include <libswscale/swscale.h>
}

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <iterator>
#include <mmreg.h>

using namespace mr;

namespace
{
constexpr int kStagingPoolSize = 4;
constexpr int kAudioLeadUs = 20000;
constexpr double kAudioGapThresholdUs = 150000.0;
constexpr size_t kMaxAudioQueueChunks = 1500;
constexpr int kMaxSilenceSamples = 48000 * 8;
constexpr int kAudioBatchPerLoop = 8;
constexpr int kOutCapHeight = 720;

struct QualityProfile
{
	const char* x264Preset;
	int swsFlags;
	int crf;
	bool cap720;
};

QualityProfile ProfileFor(const std::string& quality)
{
	if (quality == "alto")
		return {"veryfast", SWS_BILINEAR, 18, false};
	if (quality == "equilibrado")
		return {"veryfast", SWS_BILINEAR, 19, true};
	return {"superfast", SWS_FAST_BILINEAR, 20, true};
}

void ComputeOutputSize(int srcW, int srcH, bool cap720, int& outW, int& outH)
{
	if (cap720 && srcH > kOutCapHeight)
	{
		outH = kOutCapHeight;
		outW = static_cast<int>((static_cast<long long>(srcW) * kOutCapHeight + srcH / 2) / srcH);
	}
	else
	{
		outW = srcW;
		outH = srcH;
	}
	outW &= ~1;
	outH &= ~1;
	if (outW < 2)
		outW = 2;
	if (outH < 2)
		outH = 2;
}

std::mutex g_activeMutex;
Recorder* g_activeRecorder = nullptr;

double QpcFreq()
{
	static double freq = 0.0;
	if (freq <= 0.0)
	{
		LARGE_INTEGER f = {};
		QueryPerformanceFrequency(&f);
		freq = f.QuadPart > 0 ? static_cast<double>(f.QuadPart) : 1000000.0;
	}
	return freq;
}

int64_t UsToTicks(double us)
{
	return static_cast<int64_t>(us * QpcFreq() / 1000000.0);
}

std::string AvErr(int err)
{
	char buf[AV_ERROR_MAX_STRING_SIZE] = {};
	av_strerror(err, buf, sizeof(buf));
	return std::string(buf);
}

std::string HexHr(long hr)
{
	char buf[32];
	std::snprintf(buf, sizeof(buf), "0x%08lX", static_cast<unsigned long>(hr));
	return std::string(buf);
}

bool IsFourByteFormat(D3DFORMAT fmt)
{
	return fmt == D3DFMT_X8R8G8B8 || fmt == D3DFMT_A8R8G8B8;
}

AVSampleFormat InputSampleFormat(const AudioFormat& format, uint16_t& outTag)
{
	outTag = 0;
	const WAVEFORMATEX* w = format.Wfx();
	if (w == nullptr)
		return AV_SAMPLE_FMT_NONE;
	uint16_t tag = w->wFormatTag;
	if (tag == WAVE_FORMAT_EXTENSIBLE && format.raw.size() >= 40)
	{
		const uint16_t sub = *reinterpret_cast<const uint16_t*>(format.raw.data() + 24);
		if (sub != 0)
			tag = sub;
	}
	outTag = tag;
	if (tag == 3)
	{
		if (w->wBitsPerSample == 32)
			return AV_SAMPLE_FMT_FLT;
		if (w->wBitsPerSample == 64)
			return AV_SAMPLE_FMT_DBL;
		return AV_SAMPLE_FMT_NONE;
	}
	if (tag == 1)
	{
		if (w->wBitsPerSample == 16)
			return AV_SAMPLE_FMT_S16;
		if (w->wBitsPerSample == 32)
			return AV_SAMPLE_FMT_S32;
		if (w->wBitsPerSample == 8)
			return AV_SAMPLE_FMT_U8;
		return AV_SAMPLE_FMT_NONE;
	}
	return AV_SAMPLE_FMT_NONE;
}
}

struct Recorder::StagingEntry
{
	IDirect3DSurface9* surface = nullptr;
	UINT width = 0;
	UINT height = 0;
	D3DFORMAT format = D3DFMT_UNKNOWN;

	~StagingEntry()
	{
		if (surface != nullptr)
		{
			surface->Release();
			surface = nullptr;
		}
	}
};

struct Recorder::MediaPipeline
{
	AVFormatContext* fmt = nullptr;
	AVStream* vs = nullptr;
	AVStream* as = nullptr;
	AVCodecContext* vc = nullptr;
	AVCodecContext* ac = nullptr;
	AVFrame* vf = nullptr;
	AVFrame* af = nullptr;
	AVPacket* pkt = nullptr;
	SwsContext* sws = nullptr;
	SwrContext* swr = nullptr;
	int srcW = 0;
	int srcH = 0;
	int outW = 0;
	int outH = 0;
	int inRate = 0;
	int inChannels = 0;
	int inBlock = 0;
	AVSampleFormat inFmt = AV_SAMPLE_FMT_NONE;
	bool audioEnabled = false;
	bool headerWritten = false;
	std::wstring rawPath;

	~MediaPipeline()
	{
		if (sws != nullptr)
			sws_freeContext(sws);
		if (swr != nullptr)
			swr_free(&swr);
		if (vf != nullptr)
			av_frame_free(&vf);
		if (af != nullptr)
			av_frame_free(&af);
		if (pkt != nullptr)
			av_packet_free(&pkt);
		if (vc != nullptr)
			avcodec_free_context(&vc);
		if (ac != nullptr)
			avcodec_free_context(&ac);
		if (fmt != nullptr)
		{
			if (fmt->pb != nullptr)
				avio_closep(&fmt->pb);
			avformat_free_context(fmt);
		}
	}
};

Recorder::Recorder(const CaptureConfig& config) : cfg_(config)
{
}

Recorder::~Recorder()
{
	if (!stopped_.load())
		Stop();
}

bool Recorder::Start(std::string& outError)
{
	outError.clear();
	DeleteFileQuiet(cfg_.rawPath);
	startQpc_ = QpcNow();
	{
		std::lock_guard<std::mutex> lk(queueMutex_);
		videoQueue_.clear();
		audioQueue_.clear();
		stopping_ = false;
	}
	fatalFailed_.store(false);
	fatalMessage_.clear();
	writeError_.clear();
	accepting_.store(true);

	std::string audioErr;
	audioFormat_ = AudioFormat();
	audioDesc_.clear();
	audioError_.clear();
	audioOk_ = AudioCapture::Instance().Start(this, audioFormat_, audioDesc_, audioOnlyGame_, audioErr);
	if (!audioOk_)
	{
		audioError_ = audioErr.empty() ? Tr("rec.audio_unavailable") : audioErr;
		LogWarn("audio: %s; recording will continue without an audio track", audioError_.c_str());
	}

	try
	{
		encodeThread_ = std::thread(&Recorder::EncodeLoop, this);
	}
	catch (...)
	{
		accepting_.store(false);
		AudioCapture::Instance().Stop();
		outError = Tr("rec.start_thread_failed");
		return false;
	}

	{
		std::lock_guard<std::mutex> lk(g_activeMutex);
		g_activeRecorder = this;
	}
	LogInfo("capture started job=%s raw=%s", cfg_.jobId.c_str(), WideToUtf8(cfg_.rawPath).c_str());
	return true;
}

CaptureResult Recorder::Stop()
{
	CaptureResult res;
	if (stopped_.exchange(true))
		return res;
	{
		std::lock_guard<std::mutex> lk(g_activeMutex);
		if (g_activeRecorder == this)
			g_activeRecorder = nullptr;
		while (inRender_.load() > 0)
			Sleep(1);
	}
	accepting_.store(false);
	AudioCapture::Instance().Stop();
	{
		std::lock_guard<std::mutex> lk(queueMutex_);
		stopping_ = true;
	}
	queueCv_.notify_all();
	if (encodeThread_.joinable())
		encodeThread_.join();

	{
		std::lock_guard<std::mutex> lk(stagingMutex_);
		staging_.clear();
		stagingGraveyard_.clear();
		stagingWidth_ = 0;
		stagingHeight_ = 0;
		stagingFormat_ = D3DFMT_UNKNOWN;
		if (scaledRt_ != nullptr)
		{
			scaledRt_->Release();
			scaledRt_ = nullptr;
		}
		scaledWidth_ = 0;
		scaledHeight_ = 0;
		scaledFormat_ = D3DFMT_UNKNOWN;
		if (fallbackRt_ != nullptr)
		{
			fallbackRt_->Release();
			fallbackRt_ = nullptr;
		}
		fallbackWidth_ = 0;
		fallbackHeight_ = 0;
		fallbackFormat_ = D3DFMT_UNKNOWN;
	}
	{
		std::lock_guard<std::mutex> lk(queueMutex_);
		videoQueue_.clear();
		audioQueue_.clear();
		audioFree_.clear();
	}

	res.rawPath = cfg_.rawPath;
	res.rawSize = FileSize(cfg_.rawPath);
	res.rawExists = res.rawSize > 1000;
	res.srcWidth = srcWidth_;
	res.srcHeight = srcHeight_;
	res.outWidth = outWidth_;
	res.outHeight = outHeight_;
	res.framesCaptured = framesCaptured_;
	res.framesEncoded = framesEncoded_;
	res.framesDropped = framesDropped_;
	res.audioPackets = audioPacketsWritten_;
	res.audioDesc = audioDesc_;
	res.audioOnlyGame = audioOnlyGame_;
	res.audioOk = audioOk_ && audioPacketsWritten_ > 0;
	res.audioEncoded = audioPacketsWritten_ > 0;
	res.videoEncoded = framesEncoded_ > 0;
	if (fatalFailed_.load())
	{
		std::lock_guard<std::mutex> lk(fatalMutex_);
		res.error = fatalMessage_;
	}
	else if (!writeError_.empty())
	{
		res.error = writeError_;
	}
	else if (framesEncoded_ == 0)
	{
		res.error = Tr("rec.no_frames");
	}
	if (!audioOk_ && res.audioOk)
		res.audioOk = true;
	if (res.audioError.empty())
		res.audioError = audioError_;
	if (!res.audioOk && res.audioError.empty() && !audioOk_)
		res.audioError = Tr("rec.audio_unavailable");
	LogInfo("capture stopped job=%s raw=%lluB frames=%u enc=%u drop=%u audioPkts=%llu err=%s", cfg_.jobId.c_str(),
		static_cast<unsigned long long>(res.rawSize), res.framesCaptured, res.framesEncoded, res.framesDropped,
		static_cast<unsigned long long>(res.audioPackets), res.error.empty() ? "-" : res.error.c_str());
	return res;
}

void Recorder::OnAudioData(const uint8_t* data, size_t bytes, int64_t qpc)
{
	if (!accepting_.load() || bytes == 0)
		return;
	std::lock_guard<std::mutex> lk(queueMutex_);
	if (!accepting_.load() && stopping_)
		return;
	AudioChunk chunk;
	chunk.qpc = qpc;
	chunk.silent = data == nullptr;
	try
	{
		if (!audioFree_.empty())
		{
			chunk.bytes = std::move(audioFree_.back());
			audioFree_.pop_back();
		}
		if (data != nullptr)
			chunk.bytes.assign(data, data + bytes);
		else
			chunk.bytes.assign(bytes, 0);
	}
	catch (...)
	{
		return;
	}
	if (audioQueue_.size() >= kMaxAudioQueueChunks)
		audioQueue_.pop_front();
	audioQueue_.push_back(std::move(chunk));
	audioBytesIn_ += bytes;
}

void Recorder::FailPipeline(const std::string& message)
{
	if (fatalFailed_.exchange(true))
		return;
	{
		std::lock_guard<std::mutex> lk(fatalMutex_);
		fatalMessage_ = message;
	}
	LogError("recording: %s", message.c_str());
}

std::string Recorder::FatalMessage() const
{
	std::lock_guard<std::mutex> lk(const_cast<std::mutex&>(fatalMutex_));
	return fatalMessage_;
}

void Recorder::ResetDeviceResources()
{
	std::lock_guard<std::mutex> lk(stagingMutex_);
	staging_.clear();
	stagingGraveyard_.clear();
	stagingWidth_ = 0;
	stagingHeight_ = 0;
	stagingFormat_ = D3DFMT_UNKNOWN;
	if (scaledRt_ != nullptr)
	{
		scaledRt_->Release();
		scaledRt_ = nullptr;
	}
	scaledWidth_ = 0;
	scaledHeight_ = 0;
	scaledFormat_ = D3DFMT_UNKNOWN;
	if (fallbackRt_ != nullptr)
	{
		fallbackRt_->Release();
		fallbackRt_ = nullptr;
	}
	fallbackWidth_ = 0;
	fallbackHeight_ = 0;
	fallbackFormat_ = D3DFMT_UNKNOWN;
	scalePathFailed_ = false;
}

void Recorder::PresentCapture(IDirect3DDevice9* device)
{
	if (device == nullptr)
		return;
	Recorder* r = nullptr;
	{
		std::lock_guard<std::mutex> lk(g_activeMutex);
		r = g_activeRecorder;
		if (r != nullptr)
			r->inRender_.fetch_add(1);
	}
	if (r == nullptr)
		return;
	r->CaptureFrame(device);
	r->inRender_.fetch_sub(1);
}

void Recorder::RenderCallback(void*)
{
	// Fallback path: the addon D3D9 render callback is invoked inside BeginScene/EndScene.
	// It is used when the Present hook could not be installed.
	if (g_host == nullptr || g_host->getD3D9Device == nullptr)
		return;
	IDirect3DDevice9* device = static_cast<IDirect3DDevice9*>(g_host->getD3D9Device());
	if (device == nullptr)
		return;
	Recorder* r = nullptr;
	{
		std::lock_guard<std::mutex> lk(g_activeMutex);
		r = g_activeRecorder;
		if (r != nullptr)
			r->inRender_.fetch_add(1);
	}
	if (r == nullptr)
		return;
	r->CaptureFrame(device);
	r->inRender_.fetch_sub(1);
}

void Recorder::DeviceLostCallback(void*)
{
	Recorder* r = nullptr;
	{
		std::lock_guard<std::mutex> lk(g_activeMutex);
		r = g_activeRecorder;
		if (r != nullptr)
			r->inRender_.fetch_add(1);
	}
	if (r != nullptr)
	{
		r->ResetDeviceResources();
		r->inRender_.fetch_sub(1);
	}
}

void Recorder::DeviceResetCallback(void*)
{
	Recorder* r = nullptr;
	{
		std::lock_guard<std::mutex> lk(g_activeMutex);
		r = g_activeRecorder;
		if (r != nullptr)
			r->inRender_.fetch_add(1);
	}
	if (r != nullptr)
	{
		r->ResetDeviceResources();
		r->inRender_.fetch_sub(1);
	}
}

void Recorder::DrainStagingGraveyard()
{
	std::lock_guard<std::mutex> lk(stagingMutex_);
	if (stagingGraveyard_.empty())
		return;
	for (auto& e : stagingGraveyard_)
	{
		// Descarta superficies de uma geracao antiga do pool (troca de resolucao/fallback ou perda de device).
		if (e && stagingWidth_ != 0 && e->width == stagingWidth_ && e->height == stagingHeight_ &&
			e->format == stagingFormat_)
		{
			staging_.push_back(std::move(e));
		}
	}
	stagingGraveyard_.clear();
}

std::shared_ptr<Recorder::StagingEntry> Recorder::AcquireStaging(IDirect3DDevice9* device, UINT width, UINT height,
	D3DFORMAT format)
{
	const bool keyMatch = stagingWidth_ == width && stagingHeight_ == height && stagingFormat_ == format;
	if (!keyMatch)
	{
		staging_.clear();
		stagingWidth_ = width;
		stagingHeight_ = height;
		stagingFormat_ = format;
		for (int i = 0; i < kStagingPoolSize; ++i)
		{
			auto entry = std::make_shared<StagingEntry>();
			entry->width = width;
			entry->height = height;
			entry->format = format;
			const HRESULT hr = device->CreateOffscreenPlainSurface(width, height, format, D3DPOOL_SYSTEMMEM,
				&entry->surface, nullptr);
			if (FAILED(hr) || entry->surface == nullptr)
			{
				LogWarn("capture: failed to create readback surface %ux%u (%s)", width, height,
					HexHr(hr).c_str());
				staging_.clear();
				stagingWidth_ = 0;
				stagingHeight_ = 0;
				stagingFormat_ = D3DFMT_UNKNOWN;
				return nullptr;
			}
			staging_.push_back(std::move(entry));
		}
	}
	if (staging_.empty())
		return nullptr;
	auto entry = std::move(staging_.back());
	staging_.pop_back();
	return entry;
}

void Recorder::ReleaseStaging(const std::shared_ptr<StagingEntry>& entry)
{
	if (!entry)
		return;
	std::lock_guard<std::mutex> lk(stagingMutex_);
	stagingGraveyard_.push_back(entry);
}

bool Recorder::EnsureScaledTarget(IDirect3DDevice9* device, UINT width, UINT height, D3DFORMAT format)
{
	if (scaledRt_ != nullptr && scaledWidth_ == width && scaledHeight_ == height && scaledFormat_ == format)
		return true;
	if (scaledRt_ != nullptr)
	{
		scaledRt_->Release();
		scaledRt_ = nullptr;
	}
	scaledWidth_ = width;
	scaledHeight_ = height;
	scaledFormat_ = format;
	const HRESULT hr = device->CreateRenderTarget(width, height, format, D3DMULTISAMPLE_NONE, 0, FALSE, &scaledRt_,
		nullptr);
	if (FAILED(hr) || scaledRt_ == nullptr)
	{
		scaledRt_ = nullptr;
		scaledWidth_ = 0;
		scaledHeight_ = 0;
		scaledFormat_ = D3DFMT_UNKNOWN;
		return false;
	}
	return true;
}

bool Recorder::EnsureFallbackTarget(IDirect3DDevice9* device, UINT width, UINT height, D3DFORMAT format)
{
	if (fallbackRt_ != nullptr && fallbackWidth_ == width && fallbackHeight_ == height && fallbackFormat_ == format)
		return true;
	if (fallbackRt_ != nullptr)
	{
		fallbackRt_->Release();
		fallbackRt_ = nullptr;
	}
	fallbackWidth_ = width;
	fallbackHeight_ = height;
	fallbackFormat_ = format;
	const HRESULT hr = device->CreateRenderTarget(width, height, format, D3DMULTISAMPLE_NONE, 0, FALSE, &fallbackRt_,
		nullptr);
	if (FAILED(hr) || fallbackRt_ == nullptr)
	{
		fallbackRt_ = nullptr;
		fallbackWidth_ = 0;
		fallbackHeight_ = 0;
		fallbackFormat_ = D3DFMT_UNKNOWN;
		return false;
	}
	return true;
}

void Recorder::CaptureFrame(IDirect3DDevice9* device)
{
	if (!accepting_.load() || device == nullptr)
		return;
	DrainStagingGraveyard();

	const int64_t qpc = QpcNow();
	const double intervalUs = 1000000.0 / static_cast<double>(cfg_.fps > 0 ? cfg_.fps : 60);
	if (nextCaptureQpc_ != 0)
	{
		// QpcDeltaUs(qpc, nextCaptureQpc_) = nextCaptureQpc_ - qpc: positive means the next slot is still ahead.
		const double earlyUs = QpcDeltaUs(qpc, nextCaptureQpc_);
		if (earlyUs > 2000.0)
			return;
	}

	IDirect3DSurface9* backbuffer = nullptr;
	if (FAILED(device->GetBackBuffer(0, 0, D3DBACKBUFFER_TYPE_MONO, &backbuffer)) || backbuffer == nullptr)
		return;

	D3DSURFACE_DESC desc = {};
	if (FAILED(backbuffer->GetDesc(&desc)) || desc.Width == 0 || desc.Height == 0 || !IsFourByteFormat(desc.Format))
	{
		backbuffer->Release();
		return;
	}

	const QualityProfile prof = ProfileFor(cfg_.quality);
	int outW = 0;
	int outH = 0;
	ComputeOutputSize(static_cast<int>(desc.Width), static_cast<int>(desc.Height), prof.cap720, outW, outH);
	bool wantScale = (outW != static_cast<int>(desc.Width) || outH != static_cast<int>(desc.Height)) && !scalePathFailed_;
	const UINT capW = wantScale ? static_cast<UINT>(outW) : desc.Width;
	const UINT capH = wantScale ? static_cast<UINT>(outH) : desc.Height;

	std::shared_ptr<StagingEntry> entry;
	if (wantScale && !EnsureScaledTarget(device, capW, capH, desc.Format))
	{
		scalePathFailed_ = true;
		wantScale = false;
		LogWarn("capture: StretchRect unavailable for %ux%u; using direct readback", capW, capH);
	}
	{
		const UINT acqW = wantScale ? capW : desc.Width;
		const UINT acqH = wantScale ? capH : desc.Height;
		std::lock_guard<std::mutex> lk(stagingMutex_);
		entry = AcquireStaging(device, acqW, acqH, desc.Format);
	}
	if (!entry)
	{
		// Pool exhausted (encoder behind) or surface creation failed: count as dropped and try next frame.
		framesDropped_++;
		backbuffer->Release();
		return;
	}

	HRESULT hr = E_FAIL;
	if (wantScale)
	{
		HRESULT srh = device->StretchRect(backbuffer, nullptr, scaledRt_, nullptr, D3DTEXF_LINEAR);
		if (FAILED(srh))
			srh = device->StretchRect(backbuffer, nullptr, scaledRt_, nullptr, D3DTEXF_NONE);
		if (SUCCEEDED(srh))
		{
			hr = device->GetRenderTargetData(scaledRt_, entry->surface);
			if (FAILED(hr))
			{
				scalePathFailed_ = true;
				LogWarn("capture: scaled surface readback failed (%s); using direct readback",
					HexHr(hr).c_str());
			}
		}
		else
		{
			scalePathFailed_ = true;
			LogWarn("capture: StretchRect failed (%s); using direct readback", HexHr(srh).c_str());
		}
	}
	else
	{
		hr = device->GetRenderTargetData(backbuffer, entry->surface);
		if (FAILED(hr))
		{
			if (EnsureFallbackTarget(device, desc.Width, desc.Height, desc.Format) &&
				SUCCEEDED(device->StretchRect(backbuffer, nullptr, fallbackRt_, nullptr, D3DTEXF_NONE)))
			{
				hr = device->GetRenderTargetData(fallbackRt_, entry->surface);
			}
		}
	}

	if (FAILED(hr))
	{
		{
			std::lock_guard<std::mutex> lk(stagingMutex_);
			staging_.push_back(entry);
		}
		const double now = NowSteadySeconds();
		if (!readbackFailLogged_ || now - lastReadbackFailLog_ > 3.0)
		{
			readbackFailLogged_ = true;
			lastReadbackFailLog_ = now;
			LogWarn("capture: frame readback failed (%s) %ux%u fmt=%u", HexHr(hr).c_str(), desc.Width,
				desc.Height, static_cast<unsigned>(desc.Format));
		}
		backbuffer->Release();
		return;
	}

	if (firstFrameQpc_ == 0)
	{
		firstFrameQpc_ = qpc;
		t0Qpc_.store(qpc);
	}
	int64_t ptsUs = static_cast<int64_t>(std::llround(QpcDeltaUs(firstFrameQpc_, qpc)));
	if (ptsUs < 0)
		ptsUs = 0;

	{
		std::lock_guard<std::mutex> lk(queueMutex_);
		QueuedFrame qf;
		qf.staging = entry;
		qf.width = static_cast<int>(entry->width);
		qf.height = static_cast<int>(entry->height);
		qf.ptsUs = ptsUs;
		qf.qpc = qpc;
		videoQueue_.push_back(std::move(qf));
		framesCaptured_++;
		srcWidth_ = static_cast<int>(desc.Width);
		srcHeight_ = static_cast<int>(desc.Height);
	}
	backbuffer->Release();

	if (nextCaptureQpc_ == 0)
	{
		nextCaptureQpc_ = qpc + UsToTicks(intervalUs);
	}
	else
	{
		nextCaptureQpc_ += UsToTicks(intervalUs);
		if (QpcDeltaUs(nextCaptureQpc_, qpc) > intervalUs * 3.0)
			nextCaptureQpc_ = qpc + UsToTicks(intervalUs);
	}
	queueCv_.notify_one();
}

bool Recorder::InitPipeline(const QueuedFrame& first, std::string& outError)
{
	auto p = std::make_unique<MediaPipeline>();
	p->rawPath = cfg_.rawPath;
	p->srcW = first.width;
	p->srcH = first.height;
	const QualityProfile prof = ProfileFor(cfg_.quality);
	int outW = 0;
	int outH = 0;
	ComputeOutputSize(first.width, first.height, prof.cap720, outW, outH);
	p->outW = outW;
	p->outH = outH;
	if (p->outW <= 0 || p->outH <= 0)
	{
		outError = Tr("rec.invalid_resolution");
		return false;
	}

	const std::wstring dir = DirName(cfg_.rawPath);
	if (!dir.empty())
		EnsureDir(dir);
	const std::string url = WideToUtf8(cfg_.rawPath);

	int ret = avformat_alloc_output_context2(&p->fmt, nullptr, "matroska", url.c_str());
	if (ret < 0 || p->fmt == nullptr)
	{
		outError = Trf("rec.create_file_failed", AvErr(ret).c_str());
		return false;
	}

	const AVCodec* venc = avcodec_find_encoder_by_name("libx264");
	if (venc == nullptr)
	{
		outError = Tr("rec.libx264_missing");
		return false;
	}
	p->vc = avcodec_alloc_context3(venc);
	p->vc->width = p->outW;
	p->vc->height = p->outH;
	p->vc->pix_fmt = AV_PIX_FMT_YUV420P;
	p->vc->time_base = AVRational{1, 1000000};
	const int fps = cfg_.fps > 0 ? cfg_.fps : 60;
	p->vc->framerate = AVRational{fps, 1};
	p->vc->gop_size = std::max(1, fps * 2);
	p->vc->max_b_frames = 0;
	p->vc->thread_count = 1;
	p->vc->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
	av_opt_set(p->vc->priv_data, "preset", prof.x264Preset, 0);
	av_opt_set(p->vc->priv_data, "crf", std::to_string(prof.crf).c_str(), 0);
	av_opt_set(p->vc->priv_data, "tune", "zerolatency", 0);
	ret = avcodec_open2(p->vc, venc, nullptr);
	if (ret < 0)
	{
		outError = Trf("rec.open_encoder_failed", AvErr(ret).c_str());
		return false;
	}
	p->vs = avformat_new_stream(p->fmt, nullptr);
	if (p->vs == nullptr)
	{
		outError = Tr("rec.create_video_stream_failed");
		return false;
	}
	ret = avcodec_parameters_from_context(p->vs->codecpar, p->vc);
	if (ret < 0)
	{
		outError = Trf("rec.copy_video_params_failed", AvErr(ret).c_str());
		return false;
	}
	p->vs->time_base = p->vc->time_base;
	p->vs->avg_frame_rate = AVRational{fps, 1};
	p->vs->r_frame_rate = AVRational{fps, 1};

	// Audio: convert the captured format to float planar stereo 48 kHz and encode AAC.
	if (audioOk_ && audioFormat_.Valid())
	{
		const WAVEFORMATEX* w = audioFormat_.Wfx();
		uint16_t tag = 0;
		AVSampleFormat inFmt = InputSampleFormat(audioFormat_, tag);
		if (inFmt == AV_SAMPLE_FMT_NONE || w->nChannels <= 0 || w->nSamplesPerSec == 0 || w->nBlockAlign == 0)
		{
			audioError_ = Trf("rec.unsupported_audio_format", audioFormat_.Describe().c_str());
			LogWarn("audio: %s; continuing without audio", audioError_.c_str());
		}
		else
		{
			AVChannelLayout inLayout;
			av_channel_layout_default(&inLayout, w->nChannels);
			AVChannelLayout outLayout;
			av_channel_layout_default(&outLayout, 2);
			ret = swr_alloc_set_opts2(&p->swr, &outLayout, AV_SAMPLE_FMT_FLTP, 48000, &inLayout, inFmt,
				static_cast<int>(w->nSamplesPerSec), 0, nullptr);
			if (ret >= 0 && p->swr != nullptr)
				ret = swr_init(p->swr);
			av_channel_layout_uninit(&inLayout);
			av_channel_layout_uninit(&outLayout);
			if (ret < 0 || p->swr == nullptr)
			{
				audioError_ = Trf("rec.configure_audio_failed", AvErr(ret).c_str());
				LogWarn("audio: %s; continuing without audio", audioError_.c_str());
				if (p->swr != nullptr)
					swr_free(&p->swr);
			}
			else
			{
				const AVCodec* aenc = avcodec_find_encoder(AV_CODEC_ID_AAC);
				if (aenc == nullptr)
				{
					audioError_ = Tr("rec.aac_missing");
					LogWarn("audio: %s; continuing without audio", audioError_.c_str());
				}
				else
				{
					p->ac = avcodec_alloc_context3(aenc);
					p->ac->sample_rate = 48000;
					av_channel_layout_default(&p->ac->ch_layout, 2);
					p->ac->sample_fmt = AV_SAMPLE_FMT_FLTP;
					p->ac->bit_rate = cfg_.audioBitrate > 0 ? cfg_.audioBitrate : 192000;
					p->ac->time_base = AVRational{1, 48000};
					p->ac->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
					ret = avcodec_open2(p->ac, aenc, nullptr);
					if (ret < 0)
					{
						audioError_ = Trf("rec.open_aac_failed", AvErr(ret).c_str());
						LogWarn("audio: %s; continuing without audio", audioError_.c_str());
						avcodec_free_context(&p->ac);
					}
					else
					{
						p->as = avformat_new_stream(p->fmt, nullptr);
						if (p->as == nullptr)
						{
							audioError_ = Tr("rec.create_audio_stream_failed");
							avcodec_free_context(&p->ac);
						}
						else
						{
							ret = avcodec_parameters_from_context(p->as->codecpar, p->ac);
							if (ret < 0)
							{
								audioError_ = Trf("rec.copy_audio_params_failed", AvErr(ret).c_str());
								avcodec_free_context(&p->ac);
							}
							else
							{
								p->as->time_base = p->ac->time_base;
								p->inFmt = inFmt;
								p->inRate = static_cast<int>(w->nSamplesPerSec);
								p->inChannels = w->nChannels;
								p->inBlock = w->nBlockAlign;
								p->audioEnabled = true;
							}
						}
					}
				}
			}
		}
	}

	p->sws = sws_getContext(first.width, first.height, AV_PIX_FMT_BGRA, p->outW, p->outH, AV_PIX_FMT_YUV420P,
		prof.swsFlags, nullptr, nullptr, nullptr);
	if (p->sws == nullptr)
	{
		outError = Tr("rec.create_converter_failed");
		return false;
	}
	p->vf = av_frame_alloc();
	p->vf->format = AV_PIX_FMT_YUV420P;
	p->vf->width = p->outW;
	p->vf->height = p->outH;
	ret = av_frame_get_buffer(p->vf, 32);
	if (ret < 0)
	{
		outError = Trf("rec.alloc_video_frame_failed", AvErr(ret).c_str());
		return false;
	}
	if (p->audioEnabled && p->ac != nullptr)
	{
		p->af = av_frame_alloc();
		p->af->format = AV_SAMPLE_FMT_FLTP;
		p->af->sample_rate = 48000;
		av_channel_layout_default(&p->af->ch_layout, 2);
		p->af->nb_samples = 1024;
		ret = av_frame_get_buffer(p->af, 0);
		if (ret < 0)
		{
			outError = Trf("rec.alloc_audio_frame_failed", AvErr(ret).c_str());
			return false;
		}
	}
	p->pkt = av_packet_alloc();
	if (p->pkt == nullptr)
	{
		outError = Tr("rec.alloc_packet_failed");
		return false;
	}

	ret = avio_open(&p->fmt->pb, url.c_str(), AVIO_FLAG_WRITE);
	if (ret < 0)
	{
		outError = Trf("rec.open_capture_failed", AvErr(ret).c_str());
		return false;
	}
	ret = avformat_write_header(p->fmt, nullptr);
	if (ret < 0)
	{
		outError = Trf("rec.write_header_failed", AvErr(ret).c_str());
		return false;
	}
	p->headerWritten = true;
	outWidth_ = p->outW;
	outHeight_ = p->outH;
	audioOk_ = p->audioEnabled;
	LogInfo("recording: pipeline ready %dx%d %dfps profile=%s preset=%s threads=1 source=%dx%d audio=%s", p->outW,
		p->outH, fps, cfg_.quality.c_str(), prof.x264Preset, first.width, first.height,
		p->audioEnabled ? (audioDesc_ + " [" + audioFormat_.Describe() + "]").c_str() : "no audio");
	pipeline_ = std::move(p);
	return true;
}

void Recorder::ProcessVideoFrame(const QueuedFrame& frame)
{
	MediaPipeline& p = *pipeline_;
	StagingEntry* entry = frame.staging.get();
	if (frame.width != p.srcW || frame.height != p.srcH || entry == nullptr || entry->surface == nullptr)
	{
		ReleaseStaging(frame.staging);
		framesDropped_++;
		return;
	}
	D3DLOCKED_RECT locked = {};
	const HRESULT lr = entry->surface->LockRect(&locked, nullptr, D3DLOCK_READONLY);
	if (FAILED(lr) || locked.pBits == nullptr)
	{
		ReleaseStaging(frame.staging);
		framesDropped_++;
		return;
	}
	av_frame_make_writable(p.vf);
	const uint8_t* src[1] = {static_cast<const uint8_t*>(locked.pBits)};
	const int srcStride[1] = {locked.Pitch};
	sws_scale(p.sws, src, srcStride, 0, frame.height, p.vf->data, p.vf->linesize);
	entry->surface->UnlockRect();
	ReleaseStaging(frame.staging);

	int64_t pts = frame.ptsUs;
	if (pts <= lastVideoPtsUs_)
		pts = lastVideoPtsUs_ + 1000;
	lastVideoPtsUs_ = pts;
	p.vf->pts = pts;

	int ret = avcodec_send_frame(p.vc, p.vf);
	if (ret < 0)
	{
		FailPipeline(Trf("rec.send_video_failed", AvErr(ret).c_str()));
		return;
	}
	for (;;)
	{
		ret = avcodec_receive_packet(p.vc, p.pkt);
		if (ret == AVERROR(EAGAIN) || ret == AVERROR_EOF)
			break;
		if (ret < 0)
		{
			FailPipeline(Trf("rec.video_encoder_error", AvErr(ret).c_str()));
			return;
		}
		av_packet_rescale_ts(p.pkt, p.vc->time_base, p.vs->time_base);
		p.pkt->stream_index = p.vs->index;
		ret = av_interleaved_write_frame(p.fmt, p.pkt);
		av_packet_unref(p.pkt);
		if (ret < 0)
		{
			FailPipeline(Trf("rec.write_video_failed", AvErr(ret).c_str()));
			return;
		}
		framesEncoded_++;
	}
}

void Recorder::CompactAudioBuffers()
{
	if (convHead_ == 0)
		return;
	if (convHead_ >= convLeft_.size() && convHead_ >= convRight_.size())
	{
		convLeft_.clear();
		convRight_.clear();
		convHead_ = 0;
		return;
	}
	if (convHead_ >= 16384)
	{
		const size_t cutL = std::min(convHead_, convLeft_.size());
		const size_t cutR = std::min(convHead_, convRight_.size());
		convLeft_.erase(convLeft_.begin(), convLeft_.begin() + static_cast<std::ptrdiff_t>(cutL));
		convRight_.erase(convRight_.begin(), convRight_.begin() + static_cast<std::ptrdiff_t>(cutR));
		convHead_ = 0;
	}
}

void Recorder::AppendSilence(int samples)
{
	if (samples <= 0)
		return;
	if (samples > kMaxSilenceSamples)
		samples = kMaxSilenceSamples;
	CompactAudioBuffers();
	try
	{
		convLeft_.insert(convLeft_.end(), static_cast<size_t>(samples), 0.0f);
		convRight_.insert(convRight_.end(), static_cast<size_t>(samples), 0.0f);
	}
	catch (...)
	{
	}
}

void Recorder::ProcessAudioChunk(const AudioChunk& chunk)
{
	if (pipeline_ == nullptr || !pipeline_->audioEnabled || pipeline_->swr == nullptr)
		return;
	MediaPipeline& p = *pipeline_;
	if (p.inBlock <= 0 || p.inRate <= 0)
		return;

	const uint8_t* data = chunk.bytes.data();
	size_t bytes = chunk.bytes.size();
	if (bytes == 0)
		return;
	if (!inputCarry_.empty())
	{
		combined_.clear();
		const size_t need = inputCarry_.size() + bytes;
		if (combined_.capacity() < need)
			combined_.reserve(need);
		combined_.insert(combined_.end(), inputCarry_.begin(), inputCarry_.end());
		combined_.insert(combined_.end(), chunk.bytes.begin(), chunk.bytes.end());
		data = combined_.data();
		bytes = combined_.size();
	}
	const size_t frames = bytes / static_cast<size_t>(p.inBlock);
	const size_t used = frames * static_cast<size_t>(p.inBlock);
	if (frames == 0)
	{
		inputCarry_.assign(data, data + bytes);
		return;
	}
	if (used < bytes)
		inputCarry_.assign(data + used, data + bytes);
	else
		inputCarry_.clear();

	const int64_t t0 = T0Qpc();
	if (t0 <= 0)
		return;
	const double durationUs = static_cast<double>(frames) * 1000000.0 / static_cast<double>(p.inRate);
	const int64_t durationTicks = UsToTicks(durationUs);
	if (!audioStarted_)
	{
		int64_t startRelUs = static_cast<int64_t>(std::llround(QpcDeltaUs(t0, chunk.qpc))) + kAudioLeadUs;
		if (startRelUs < 0)
			startRelUs = 0;
		const int leadSamples = static_cast<int>(startRelUs * 48000 / 1000000);
		if (leadSamples > 0)
			AppendSilence(leadSamples);
		audioStarted_ = true;
		audioExpectedEndQpc_ = chunk.qpc + durationTicks;
	}
	else
	{
		const double gapUs = QpcDeltaUs(audioExpectedEndQpc_, chunk.qpc);
		if (gapUs > kAudioGapThresholdUs)
		{
			const int gapSamples = static_cast<int>(static_cast<int64_t>(gapUs) * 48000 / 1000000);
			if (gapSamples > 0)
				AppendSilence(gapSamples);
		}
		audioExpectedEndQpc_ = chunk.qpc + durationTicks;
	}

	const int maxOut = static_cast<int>(av_rescale_rnd(swr_get_delay(p.swr, p.inRate) + static_cast<int64_t>(frames), 48000,
		p.inRate, AV_ROUND_UP)) + 32;
	if (static_cast<int>(tmpLeft_.size()) < maxOut)
		tmpLeft_.resize(static_cast<size_t>(maxOut));
	if (static_cast<int>(tmpRight_.size()) < maxOut)
		tmpRight_.resize(static_cast<size_t>(maxOut));
	uint8_t* outPtrs[2] = {reinterpret_cast<uint8_t*>(tmpLeft_.data()), reinterpret_cast<uint8_t*>(tmpRight_.data())};
	const uint8_t* inPtrs[1] = {data};
	const int got = swr_convert(p.swr, outPtrs, maxOut, inPtrs, static_cast<int>(frames));
	if (got < 0)
	{
		static bool swrErrorLogged = false;
		if (!swrErrorLogged)
		{
			swrErrorLogged = true;
			LogWarn("audio: conversion failed (%s)", AvErr(got).c_str());
		}
		return;
	}
	if (got > 0)
	{
		convLeft_.insert(convLeft_.end(), tmpLeft_.begin(), tmpLeft_.begin() + got);
		convRight_.insert(convRight_.end(), tmpRight_.begin(), tmpRight_.begin() + got);
	}

	EmitAudioFrames(false);
}

void Recorder::EmitAudioFrames(bool padRemainder)
{
	if (pipeline_ == nullptr || !pipeline_->audioEnabled || pipeline_->ac == nullptr)
		return;
	MediaPipeline& p = *pipeline_;
	if (padRemainder)
	{
		const size_t avail = convLeft_.size() > convHead_ ? convLeft_.size() - convHead_ : 0;
		const size_t rem = avail % 1024u;
		if (rem != 0)
			AppendSilence(static_cast<int>(1024u - rem));
	}
	while (convLeft_.size() >= convHead_ + 1024u && convRight_.size() >= convHead_ + 1024u)
	{
		if (fatalFailed_.load())
			return;
		av_frame_make_writable(p.af);
		std::memcpy(p.af->data[0], convLeft_.data() + convHead_, 1024u * sizeof(float));
		std::memcpy(p.af->data[1], convRight_.data() + convHead_, 1024u * sizeof(float));
		p.af->pts = audioEmittedSamples_;
		p.af->nb_samples = 1024;
		const int ret = avcodec_send_frame(p.ac, p.af);
		if (ret < 0)
		{
			FailPipeline(Trf("rec.send_audio_failed", AvErr(ret).c_str()));
			return;
		}
		audioEmittedSamples_ += 1024;
		convHead_ += 1024;
		for (;;)
		{
			const int r = avcodec_receive_packet(p.ac, p.pkt);
			if (r == AVERROR(EAGAIN) || r == AVERROR_EOF)
				break;
			if (r < 0)
			{
				FailPipeline(Trf("rec.audio_encoder_error", AvErr(r).c_str()));
				return;
			}
			av_packet_rescale_ts(p.pkt, p.ac->time_base, p.as->time_base);
			p.pkt->stream_index = p.as->index;
			const int wr = av_interleaved_write_frame(p.fmt, p.pkt);
			av_packet_unref(p.pkt);
			if (wr < 0)
			{
				FailPipeline(Trf("rec.write_audio_failed", AvErr(wr).c_str()));
				return;
			}
			audioPacketsWritten_++;
		}
	}
	CompactAudioBuffers();
}

void Recorder::EncodeLoop()
{
	SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
	for (;;)
	{
		QueuedFrame videoFrame;
		bool hasVideo = false;
		std::array<AudioChunk, kAudioBatchPerLoop> audioBatch;
		int audioCount = 0;
		{
			std::unique_lock<std::mutex> lk(queueMutex_);
			if (videoQueue_.empty() && !stopping_)
			{
				queueCv_.wait(lk, [this] { return stopping_ || !videoQueue_.empty(); });
			}
			if (videoQueue_.empty() && stopping_ && (audioQueue_.empty() || pipeline_ == nullptr))
				break;
			if (!videoQueue_.empty())
			{
				videoFrame = std::move(videoQueue_.front());
				videoQueue_.pop_front();
				hasVideo = true;
			}
			if (pipeline_ != nullptr || stopping_)
			{
				while (audioCount < kAudioBatchPerLoop && !audioQueue_.empty())
				{
					audioBatch[static_cast<size_t>(audioCount)] = std::move(audioQueue_.front());
					audioQueue_.pop_front();
					audioCount++;
				}
			}
		}

		if (hasVideo)
		{
			if (!pipeline_ && !fatalFailed_.load())
			{
				std::string err;
				if (!InitPipeline(videoFrame, err))
					FailPipeline(err);
			}
			if (pipeline_)
				ProcessVideoFrame(videoFrame);
			else
			{
				ReleaseStaging(videoFrame.staging);
				videoFrame.staging.reset();
			}
		}

		if (audioCount > 0)
		{
			if (pipeline_ != nullptr && !fatalFailed_.load())
			{
				for (int i = 0; i < audioCount; ++i)
					ProcessAudioChunk(audioBatch[static_cast<size_t>(i)]);
			}
			std::lock_guard<std::mutex> lk(queueMutex_);
			for (int i = 0; i < audioCount; ++i)
			{
				std::vector<uint8_t>& buf = audioBatch[static_cast<size_t>(i)].bytes;
				if (buf.capacity() > 0 && buf.capacity() <= 131072 && audioFree_.size() < 32)
					audioFree_.push_back(std::move(buf));
			}
		}
	}

	// Process any audio chunks still queued after the last video frame.
	if (pipeline_ != nullptr && !fatalFailed_.load())
	{
		for (;;)
		{
			AudioChunk chunk;
			bool has = false;
			{
				std::lock_guard<std::mutex> lk(queueMutex_);
				if (!audioQueue_.empty())
				{
					chunk = std::move(audioQueue_.front());
					audioQueue_.pop_front();
					has = true;
				}
			}
			if (!has)
				break;
			ProcessAudioChunk(chunk);
		}
	}

	if (pipeline_ != nullptr)
	{
		MediaPipeline& p = *pipeline_;
		if (!fatalFailed_.load())
		{
			if (p.audioEnabled && p.ac != nullptr)
			{
				EmitAudioFrames(true);
				if (!fatalFailed_.load())
				{
					avcodec_send_frame(p.ac, nullptr);
					for (;;)
					{
						const int r = avcodec_receive_packet(p.ac, p.pkt);
						if (r == AVERROR(EAGAIN) || r == AVERROR_EOF)
							break;
						if (r < 0)
						{
							FailPipeline(Trf("rec.finalize_audio_failed", AvErr(r).c_str()));
							break;
						}
						av_packet_rescale_ts(p.pkt, p.ac->time_base, p.as->time_base);
						p.pkt->stream_index = p.as->index;
						const int wr = av_interleaved_write_frame(p.fmt, p.pkt);
						av_packet_unref(p.pkt);
						if (wr < 0)
						{
							FailPipeline(Trf("rec.write_audio_failed", AvErr(wr).c_str()));
							break;
						}
						audioPacketsWritten_++;
					}
				}
			}
			if (!fatalFailed_.load() && p.vc != nullptr)
			{
				avcodec_send_frame(p.vc, nullptr);
				for (;;)
				{
					const int r = avcodec_receive_packet(p.vc, p.pkt);
					if (r == AVERROR(EAGAIN) || r == AVERROR_EOF)
						break;
					if (r < 0)
					{
						FailPipeline(Trf("rec.finalize_video_failed", AvErr(r).c_str()));
						break;
					}
					av_packet_rescale_ts(p.pkt, p.vc->time_base, p.vs->time_base);
					p.pkt->stream_index = p.vs->index;
					const int wr = av_interleaved_write_frame(p.fmt, p.pkt);
					av_packet_unref(p.pkt);
					if (wr < 0)
					{
						FailPipeline(Trf("rec.write_video_failed", AvErr(wr).c_str()));
						break;
					}
					framesEncoded_++;
				}
			}
		}
		if (p.headerWritten && p.fmt != nullptr)
		{
			const int wr = av_write_trailer(p.fmt);
			if (wr < 0 && !fatalFailed_.load())
				writeError_ = Trf("rec.finalize_capture_failed", AvErr(wr).c_str());
		}
		pipeline_.reset();
	}

	// Return any remaining staging entries so the COM surfaces are released with the device still alive.
	{
		std::lock_guard<std::mutex> lk(stagingMutex_);
		for (auto& e : stagingGraveyard_)
			staging_.push_back(std::move(e));
		stagingGraveyard_.clear();
	}
}

bool ProbeMedia(const std::wstring& path, MediaInfo& outInfo)
{
	outInfo = MediaInfo();
	if (!FileExists(path) || FileSize(path) <= 0)
		return false;
	const std::string url = WideToUtf8(path);
	AVFormatContext* in = nullptr;
	int ret = avformat_open_input(&in, url.c_str(), nullptr, nullptr);
	if (ret < 0 || in == nullptr)
		return false;
	ret = avformat_find_stream_info(in, nullptr);
	if (ret < 0)
	{
		avformat_close_input(&in);
		return false;
	}
	outInfo.valid = true;
	for (unsigned i = 0; i < in->nb_streams; ++i)
	{
		AVStream* st = in->streams[i];
		if (st->codecpar->codec_type == AVMEDIA_TYPE_VIDEO && !outInfo.hasVideo)
		{
			outInfo.hasVideo = true;
			outInfo.width = st->codecpar->width;
			outInfo.height = st->codecpar->height;
		}
		else if (st->codecpar->codec_type == AVMEDIA_TYPE_AUDIO)
		{
			outInfo.hasAudio = true;
		}
	}
	if (in->duration != AV_NOPTS_VALUE && in->duration > 0)
	{
		outInfo.duration = static_cast<double>(in->duration) / AV_TIME_BASE;
		outInfo.hasDuration = true;
	}
	else
	{
		int64_t best = 0;
		for (unsigned i = 0; i < in->nb_streams; ++i)
		{
			AVStream* st = in->streams[i];
			if (st->duration != AV_NOPTS_VALUE && st->duration > 0)
			{
				const int64_t us = av_rescale_q(st->duration, st->time_base, AVRational{1, AV_TIME_BASE});
				if (us > best)
					best = us;
			}
		}
		if (best > 0)
		{
			outInfo.duration = static_cast<double>(best) / AV_TIME_BASE;
			outInfo.hasDuration = true;
		}
	}
	avformat_close_input(&in);
	return true;
}

bool RemuxMedia(const std::wstring& src, const std::wstring& dst, const std::string& format, const std::string& encode, int crf,
	std::string& outError, const std::atomic<bool>* cancel)
{
	outError.clear();
	const std::wstring dir = DirName(dst);
	if (!dir.empty())
		EnsureDir(dir);
	DeleteFileQuiet(dst);
	const auto isCancelled = [&]() -> bool { return cancel != nullptr && cancel->load(); };

	AVFormatContext* in = nullptr;
	AVFormatContext* out = nullptr;
	AVCodecContext* dec = nullptr;
	AVCodecContext* enc = nullptr;
	SwsContext* sws = nullptr;
	AVFrame* decodeFrame = nullptr;
	AVFrame* encodeFrame = nullptr;
	AVPacket* ipkt = nullptr;
	AVPacket* opkt = nullptr;
	bool ok = true;

	auto cleanup = [&]() {
		if (ipkt != nullptr)
			av_packet_free(&ipkt);
		if (opkt != nullptr)
			av_packet_free(&opkt);
		if (decodeFrame != nullptr)
			av_frame_free(&decodeFrame);
		if (encodeFrame != nullptr)
			av_frame_free(&encodeFrame);
		if (sws != nullptr)
			sws_freeContext(sws);
		if (enc != nullptr)
			avcodec_free_context(&enc);
		if (dec != nullptr)
			avcodec_free_context(&dec);
		if (out != nullptr)
		{
			if (out->pb != nullptr)
				avio_closep(&out->pb);
			avformat_free_context(out);
		}
		if (in != nullptr)
			avformat_close_input(&in);
	};

	const std::string srcUrl = WideToUtf8(src);
	const std::string dstUrl = WideToUtf8(dst);
	int ret = avformat_open_input(&in, srcUrl.c_str(), nullptr, nullptr);
	if (ret < 0 || in == nullptr)
	{
		outError = Trf("remux.open_raw_failed", AvErr(ret).c_str());
		cleanup();
		return false;
	}
	ret = avformat_find_stream_info(in, nullptr);
	if (ret < 0)
	{
		outError = Trf("remux.read_raw_failed", AvErr(ret).c_str());
		cleanup();
		return false;
	}

	const int vIn = av_find_best_stream(in, AVMEDIA_TYPE_VIDEO, -1, -1, nullptr, 0);
	const int aIn = av_find_best_stream(in, AVMEDIA_TYPE_AUDIO, -1, -1, nullptr, 0);
	if (vIn < 0)
	{
		outError = Tr("remux.no_video_track");
		cleanup();
		return false;
	}
	const bool encodeVideo = encode == "encode";

	ret = avformat_alloc_output_context2(&out, nullptr, format == "mkv" ? "matroska" : "mp4", dstUrl.c_str());
	if (ret < 0 || out == nullptr)
	{
		outError = Trf("remux.create_final_failed", AvErr(ret).c_str());
		cleanup();
		return false;
	}

	AVStream* vOut = nullptr;
	AVStream* aOut = nullptr;
	const AVStream* vInStream = in->streams[vIn];
	const AVStream* aInStream = aIn >= 0 ? in->streams[aIn] : nullptr;

	if (!encodeVideo)
	{
		vOut = avformat_new_stream(out, nullptr);
		if (vOut == nullptr)
		{
			outError = Tr("remux.create_video_stream_failed");
			cleanup();
			return false;
		}
		ret = avcodec_parameters_copy(vOut->codecpar, vInStream->codecpar);
		if (ret < 0)
		{
			outError = Trf("remux.copy_video_failed", AvErr(ret).c_str());
			cleanup();
			return false;
		}
		vOut->codecpar->codec_tag = 0;
		vOut->time_base = vInStream->time_base;
		vOut->avg_frame_rate = vInStream->avg_frame_rate;
		vOut->r_frame_rate = vInStream->r_frame_rate;
		vOut->sample_aspect_ratio = vInStream->sample_aspect_ratio;
	}
	else
	{
		const AVCodec* dcodec = avcodec_find_decoder(vInStream->codecpar->codec_id);
		if (dcodec == nullptr)
		{
			outError = Tr("remux.video_decoder_missing");
			cleanup();
			return false;
		}
		dec = avcodec_alloc_context3(dcodec);
		ret = avcodec_parameters_to_context(dec, vInStream->codecpar);
		if (ret >= 0)
			ret = avcodec_open2(dec, dcodec, nullptr);
		if (ret < 0)
		{
			outError = Trf("remux.open_decoder_failed", AvErr(ret).c_str());
			cleanup();
			return false;
		}

		const AVCodec* ecodec = avcodec_find_encoder_by_name("libx264");
		if (ecodec == nullptr)
		{
			outError = Tr("rec.libx264_missing");
			cleanup();
			return false;
		}
		enc = avcodec_alloc_context3(ecodec);
		enc->width = vInStream->codecpar->width;
		enc->height = vInStream->codecpar->height;
		enc->pix_fmt = AV_PIX_FMT_YUV420P;
		AVRational fr = vInStream->avg_frame_rate;
		if (fr.num <= 0 || fr.den <= 0)
			fr = AVRational{60, 1};
		enc->time_base = vInStream->time_base;
		enc->framerate = fr;
		enc->gop_size = std::max(30, std::min(600, static_cast<int>(2.0 * fr.num / fr.den)));
		enc->max_b_frames = 0;
		enc->flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
		av_opt_set(enc->priv_data, "preset", "fast", 0);
		av_opt_set(enc->priv_data, "crf", std::to_string(std::max(14, std::min(32, crf))).c_str(), 0);
		ret = avcodec_open2(enc, ecodec, nullptr);
		if (ret < 0)
		{
			outError = Trf("remux.open_encoder_failed", AvErr(ret).c_str());
			cleanup();
			return false;
		}
		vOut = avformat_new_stream(out, nullptr);
		if (vOut == nullptr)
		{
			outError = Tr("remux.create_video_stream_failed");
			cleanup();
			return false;
		}
		ret = avcodec_parameters_from_context(vOut->codecpar, enc);
		if (ret < 0)
		{
			outError = Trf("remux.copy_encoder_params_failed", AvErr(ret).c_str());
			cleanup();
			return false;
		}
		vOut->codecpar->codec_tag = 0;
		vOut->time_base = enc->time_base;
		vOut->avg_frame_rate = fr;
		vOut->r_frame_rate = fr;
	}

	if (aInStream != nullptr)
	{
		aOut = avformat_new_stream(out, nullptr);
		if (aOut == nullptr)
		{
			outError = Tr("remux.create_audio_stream_failed");
			cleanup();
			return false;
		}
		ret = avcodec_parameters_copy(aOut->codecpar, aInStream->codecpar);
		if (ret < 0)
		{
			outError = Trf("remux.copy_audio_failed", AvErr(ret).c_str());
			cleanup();
			return false;
		}
		aOut->codecpar->codec_tag = 0;
		aOut->time_base = aInStream->time_base;
	}

	if ((out->oformat->flags & AVFMT_NOFILE) == 0)
	{
		ret = avio_open(&out->pb, dstUrl.c_str(), AVIO_FLAG_WRITE);
		if (ret < 0)
		{
			outError = Trf("remux.open_final_failed", AvErr(ret).c_str());
			cleanup();
			return false;
		}
	}
	AVDictionary* muxOptions = nullptr;
	if (format == "mp4")
		av_dict_set(&muxOptions, "movflags", "+faststart", 0);
	ret = avformat_write_header(out, &muxOptions);
	av_dict_free(&muxOptions);
	if (ret < 0)
	{
		outError = Trf("remux.write_header_failed", AvErr(ret).c_str());
		cleanup();
		return false;
	}

	ipkt = av_packet_alloc();
	opkt = av_packet_alloc();

	auto writePacket = [&](AVPacket* pkt, AVStream* stream, AVRational srcTb) -> bool {
		av_packet_rescale_ts(pkt, srcTb, stream->time_base);
		pkt->stream_index = stream->index;
		pkt->pos = -1;
		const int wr = av_interleaved_write_frame(out, pkt);
		av_packet_unref(pkt);
		if (wr < 0)
		{
			outError = Trf("remux.write_final_failed", AvErr(wr).c_str());
			return false;
		}
		return true;
	};

	if (!encodeVideo)
	{
		while (ok && !isCancelled())
		{
			const int r = av_read_frame(in, ipkt);
			if (r < 0)
				break;
			if (ipkt->stream_index == vIn)
			{
				ok = writePacket(ipkt, vOut, vInStream->time_base);
			}
			else if (aIn >= 0 && ipkt->stream_index == aIn)
			{
				ok = writePacket(ipkt, aOut, aInStream->time_base);
			}
			else
			{
				av_packet_unref(ipkt);
			}
		}
		if (isCancelled())
		{
			outError = Tr("remux.cancelled");
			ok = false;
		}
	}
	else
	{
		decodeFrame = av_frame_alloc();
		encodeFrame = av_frame_alloc();
		encodeFrame->format = AV_PIX_FMT_YUV420P;
		encodeFrame->width = enc->width;
		encodeFrame->height = enc->height;
		ret = av_frame_get_buffer(encodeFrame, 0);
		if (ret < 0)
		{
			outError = Trf("remux.alloc_frame_failed", AvErr(ret).c_str());
			cleanup();
			return false;
		}
		int64_t lastPts = 0;
		bool haveLastPts = false;

		auto drainEncoder = [&]() -> bool {
			for (;;)
			{
				if (isCancelled())
				{
					outError = Tr("remux.cancelled");
					return false;
				}
				const int r = avcodec_receive_packet(enc, opkt);
				if (r == AVERROR(EAGAIN) || r == AVERROR_EOF)
					return true;
				if (r < 0)
				{
					outError = Trf("remux.encoder_error", AvErr(r).c_str());
					return false;
				}
				if (!writePacket(opkt, vOut, enc->time_base))
					return false;
			}
		};
		auto drainDecoder = [&]() -> bool {
			for (;;)
			{
				if (isCancelled())
				{
					outError = Tr("remux.cancelled");
					return false;
				}
				const int r = avcodec_receive_frame(dec, decodeFrame);
				if (r == AVERROR(EAGAIN) || r == AVERROR_EOF)
					return true;
				if (r < 0)
				{
					outError = Trf("remux.decode_video_failed", AvErr(r).c_str());
					return false;
				}
				const AVPixelFormat inPix = static_cast<AVPixelFormat>(decodeFrame->format);
				if (inPix != AV_PIX_FMT_YUV420P || decodeFrame->width != enc->width || decodeFrame->height != enc->height)
				{
					if (sws == nullptr)
					{
						sws = sws_getContext(decodeFrame->width, decodeFrame->height, inPix, enc->width, enc->height,
							AV_PIX_FMT_YUV420P, SWS_BILINEAR, nullptr, nullptr, nullptr);
					}
					if (sws == nullptr)
					{
						outError = Tr("remux.convert_video_failed");
						return false;
					}
					av_frame_make_writable(encodeFrame);
					sws_scale(sws, decodeFrame->data, decodeFrame->linesize, 0, decodeFrame->height, encodeFrame->data,
						encodeFrame->linesize);
				}
				else
				{
					av_frame_make_writable(encodeFrame);
					for (int plane = 0; plane < 3; ++plane)
					{
						const int height = plane == 0 ? decodeFrame->height : (decodeFrame->height + 1) / 2;
						if (decodeFrame->linesize[plane] == encodeFrame->linesize[plane])
						{
							std::memcpy(encodeFrame->data[plane], decodeFrame->data[plane],
								static_cast<size_t>(decodeFrame->linesize[plane]) * height);
						}
						else
						{
							const int rowBytes = plane == 0 ? decodeFrame->width : (decodeFrame->width + 1) / 2;
							for (int y = 0; y < height; ++y)
								std::memcpy(encodeFrame->data[plane] + y * encodeFrame->linesize[plane],
									decodeFrame->data[plane] + y * decodeFrame->linesize[plane], rowBytes);
						}
					}
				}
				int64_t ts = decodeFrame->best_effort_timestamp != AV_NOPTS_VALUE ? decodeFrame->best_effort_timestamp
																				  : decodeFrame->pts;
				if (ts == AV_NOPTS_VALUE)
					ts = haveLastPts ? lastPts + 1 : 0;
				if (haveLastPts && ts <= lastPts)
					ts = lastPts + 1;
				lastPts = ts;
				haveLastPts = true;
				encodeFrame->pts = ts;
				int sr = avcodec_send_frame(enc, encodeFrame);
				if (sr < 0)
				{
					outError = Trf("remux.send_frame_failed", AvErr(sr).c_str());
					return false;
				}
				if (!drainEncoder())
					return false;
			}
		};

		while (ok && !isCancelled())
		{
			const int r = av_read_frame(in, ipkt);
			if (r < 0)
				break;
			if (ipkt->stream_index == vIn)
			{
				const int sr = avcodec_send_packet(dec, ipkt);
				av_packet_unref(ipkt);
				if (sr < 0 && sr != AVERROR(EAGAIN))
				{
					outError = Trf("remux.decode_video_failed", AvErr(sr).c_str());
					ok = false;
					break;
				}
				if (!drainDecoder())
				{
					ok = false;
					break;
				}
			}
			else if (aIn >= 0 && ipkt->stream_index == aIn)
			{
				ok = writePacket(ipkt, aOut, aInStream->time_base);
			}
			else
			{
				av_packet_unref(ipkt);
			}
		}
		if (ok && isCancelled())
		{
			outError = Tr("remux.cancelled");
			ok = false;
		}
		if (ok)
		{
			avcodec_send_packet(dec, nullptr);
			if (!drainDecoder())
				ok = false;
		}
		if (ok)
		{
			avcodec_send_frame(enc, nullptr);
			if (!drainEncoder())
				ok = false;
		}
	}

	if (ok)
	{
		ret = av_write_trailer(out);
		if (ret < 0)
		{
			outError = Trf("remux.finalize_failed", AvErr(ret).c_str());
			ok = false;
		}
	}
	cleanup();
	return ok;
}
