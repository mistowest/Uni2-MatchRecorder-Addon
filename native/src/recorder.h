#pragma once

#include <windows.h>
#include <d3d9.h>

#include <atomic>
#include <condition_variable>
#include <cstdint>
#include <deque>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "audio_capture.h"

struct CaptureConfig
{
	std::string jobId;
	std::string kind;
	std::string format = "mp4";
	std::string encode = "copy";
	int crf = 20;
	int fps = 60;
	int audioBitrate = 192000;
	std::string quality = "leve"; // leve | equilibrado | alto
	std::wstring rawPath;
};

struct CaptureResult
{
	bool rawExists = false;
	bool audioOk = false;
	bool audioOnlyGame = true;
	bool videoEncoded = false;
	bool audioEncoded = false;
	std::wstring rawPath;
	uint64_t rawSize = 0;
	int srcWidth = 0;
	int srcHeight = 0;
	int outWidth = 0;
	int outHeight = 0;
	uint32_t framesCaptured = 0;
	uint32_t framesEncoded = 0;
	uint32_t framesDropped = 0;
	uint64_t audioPackets = 0;
	std::string audioDesc;
	std::string audioError;
	std::string error;
};

struct MediaInfo
{
	bool valid = false;
	bool hasVideo = false;
	bool hasAudio = false;
	bool hasDuration = false;
	double duration = 0.0;
	int width = 0;
	int height = 0;
};

bool ProbeMedia(const std::wstring& path, MediaInfo& outInfo);
bool RemuxMedia(const std::wstring& src, const std::wstring& dst, const std::string& format, const std::string& encode, int crf,
	std::string& outError, const std::atomic<bool>* cancel = nullptr);

class Recorder : public AudioSink
{
public:
	explicit Recorder(const CaptureConfig& config);
	~Recorder() override;

	bool Start(std::string& outError);
	CaptureResult Stop();

	void OnAudioData(const uint8_t* data, size_t bytes, int64_t qpc) override;

	bool FatalFailed() const { return fatalFailed_.load(); }
	std::string FatalMessage() const;

	// Called from the Present hook (render thread), before the frame is presented.
	static void PresentCapture(IDirect3DDevice9* device);
	// Fallback called from the addon D3D9 render callback when the Present hook is unavailable.
	static void RenderCallback(void* user);
	static void DeviceLostCallback(void* user);
	static void DeviceResetCallback(void* user);

	struct MediaPipeline;

private:
	struct StagingEntry;

	struct QueuedFrame
	{
		std::shared_ptr<StagingEntry> staging;
		int width = 0;
		int height = 0;
		int64_t ptsUs = 0;
		int64_t qpc = 0;
	};

	struct AudioChunk
	{
		std::vector<uint8_t> bytes;
		bool silent = false;
		int64_t qpc = 0;
	};

	void CaptureFrame(IDirect3DDevice9* device);
	void ResetDeviceResources();
	std::shared_ptr<StagingEntry> AcquireStaging(IDirect3DDevice9* device, UINT width, UINT height, D3DFORMAT format);
	void ReleaseStaging(const std::shared_ptr<StagingEntry>& entry);
	void DrainStagingGraveyard();
	bool EnsureScaledTarget(IDirect3DDevice9* device, UINT width, UINT height, D3DFORMAT format);
	bool EnsureFallbackTarget(IDirect3DDevice9* device, UINT width, UINT height, D3DFORMAT format);

	void EncodeLoop();
	bool InitPipeline(const QueuedFrame& first, std::string& outError);
	void ProcessVideoFrame(const QueuedFrame& frame);
	void ProcessAudioChunk(const AudioChunk& chunk);
	void AppendSilence(int samples);
	void CompactAudioBuffers();
	void EmitAudioFrames(bool padRemainder);
	void FailPipeline(const std::string& message);
	int64_t T0Qpc() const { return t0Qpc_.load(); }

	CaptureConfig cfg_;
	std::atomic<bool> fatalFailed_{false};
	std::atomic<bool> accepting_{false};
	std::atomic<bool> stopped_{false};
	std::atomic<int> inRender_{0};
	std::atomic<int64_t> t0Qpc_{0};
	std::mutex fatalMutex_;
	std::string fatalMessage_;
	std::string writeError_;

	std::mutex queueMutex_;
	std::condition_variable queueCv_;
	std::deque<QueuedFrame> videoQueue_;
	std::deque<AudioChunk> audioQueue_;
	std::vector<std::vector<uint8_t>> audioFree_;
	bool stopping_ = false;

	std::thread encodeThread_;

	// Encoder-thread state
	std::unique_ptr<MediaPipeline> pipeline_;
	std::vector<uint8_t> inputCarry_;
	std::vector<uint8_t> combined_;
	std::vector<float> tmpLeft_;
	std::vector<float> tmpRight_;
	std::vector<float> convLeft_;
	std::vector<float> convRight_;
	size_t convHead_ = 0;
	int64_t audioEmittedSamples_ = 0;
	bool audioStarted_ = false;
	int64_t audioExpectedEndQpc_ = 0;
	uint64_t audioPacketsWritten_ = 0;
	uint32_t framesEncoded_ = 0;
	int64_t lastVideoPtsUs_ = -1;

	// Capture-wide state
	int64_t startQpc_ = 0;
	AudioFormat audioFormat_;
	std::string audioDesc_;
	bool audioOnlyGame_ = true;
	bool audioOk_ = false;
	std::string audioError_;
	std::atomic<uint32_t> framesCaptured_{0};
	std::atomic<uint32_t> framesDropped_{0};
	std::atomic<int> srcWidth_{0};
	std::atomic<int> srcHeight_{0};
	std::atomic<int> outWidth_{0};
	std::atomic<int> outHeight_{0};

	// Staging pool: SYSTEMMEM surfaces owned by the pool, handed to the encode thread through
	// shared_ptr until the readback is consumed. The render thread only calls GetRenderTargetData
	// and enqueues the surface; LockRect + sws_scale happen on the encode thread.
	std::mutex stagingMutex_;
	std::vector<std::shared_ptr<StagingEntry>> staging_;
	std::vector<std::shared_ptr<StagingEntry>> stagingGraveyard_;
	UINT stagingWidth_ = 0;
	UINT stagingHeight_ = 0;
	D3DFORMAT stagingFormat_ = D3DFMT_UNKNOWN;
	IDirect3DSurface9* scaledRt_ = nullptr;
	UINT scaledWidth_ = 0;
	UINT scaledHeight_ = 0;
	D3DFORMAT scaledFormat_ = D3DFMT_UNKNOWN;
	IDirect3DSurface9* fallbackRt_ = nullptr;
	UINT fallbackWidth_ = 0;
	UINT fallbackHeight_ = 0;
	D3DFORMAT fallbackFormat_ = D3DFMT_UNKNOWN;
	bool scalePathFailed_ = false;
	bool readbackFailLogged_ = false;
	double lastReadbackFailLog_ = -100.0;

	// Render-thread state only
	int64_t nextCaptureQpc_ = 0;
	int64_t firstFrameQpc_ = 0;
	uint64_t audioBytesIn_ = 0;
};
