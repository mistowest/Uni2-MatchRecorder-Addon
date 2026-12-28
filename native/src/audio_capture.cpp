#include "audio_capture.h"
#include "i18n.h"
#include "util.h"

#include <objbase.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <propvarutil.h>
#include <ksmedia.h>

#include <atomic>
#include <cstring>
#include <vector>

using namespace mr;

namespace
{
#ifndef MR_VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK
#define MR_VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK L"VAD\\Process_Loopback"
#endif

enum MrAudioActivationType
{
	MR_AUDIO_ACTIVATION_DEFAULT = 0,
	MR_AUDIO_ACTIVATION_PROCESS_LOOPBACK = 1
};

enum MrProcessLoopbackMode
{
	MR_PROCESS_LOOPBACK_INCLUDE_TARGET_PROCESS_TREE = 0,
	MR_PROCESS_LOOPBACK_EXCLUDE_TARGET_PROCESS_TREE = 1
};

struct MrProcessLoopbackParams
{
	DWORD TargetProcessId;
	MrProcessLoopbackMode ProcessLoopbackMode;
};

struct MrAudioActivationParams
{
	MrAudioActivationType ActivationType;
	union
	{
		MrProcessLoopbackParams ProcessLoopbackParams;
	};
};

typedef HRESULT(WINAPI* ActivateAudioInterfaceAsyncFn)(
	LPCWSTR deviceInterfacePath,
	REFIID riid,
	PROPVARIANT* activationParams,
	IActivateAudioInterfaceCompletionHandler* completionHandler,
	IActivateAudioInterfaceAsyncOperation** activationOperation);

struct WineHookState
{
	bool installed = false;
	void** vtable = nullptr;
	void* originalGetBuffer = nullptr;
	void* originalReleaseBuffer = nullptr;
	AudioFormat mixFormat;
	UINT32 blockAlign = 0;
	UINT32 sampleRate = 0;
};

WineHookState g_wineHook;
SRWLOCK g_pendingLock = SRWLOCK_INIT;

struct PendingRenderBuffer
{
	void* client = nullptr;
	uint8_t* data = nullptr;
	UINT32 frames = 0;
};
PendingRenderBuffer g_pending[8] = {};

typedef HRESULT(STDMETHODCALLTYPE* GetBufferFn)(IAudioRenderClient*, UINT32, BYTE**);
typedef HRESULT(STDMETHODCALLTYPE* ReleaseBufferFn)(IAudioRenderClient*, UINT32, DWORD);

HRESULT STDMETHODCALLTYPE WineGetBufferHook(IAudioRenderClient* self, UINT32 frames, BYTE** data)
{
	GetBufferFn original = reinterpret_cast<GetBufferFn>(g_wineHook.originalGetBuffer);
	if (original == nullptr)
		return E_FAIL;
	const HRESULT hr = original(self, frames, data);
	if (SUCCEEDED(hr) && data != nullptr)
	{
		AcquireSRWLockExclusive(&g_pendingLock);
		int slot = -1;
		int empty = -1;
		for (int i = 0; i < 8; ++i)
		{
			if (g_pending[i].client == self)
			{
				slot = i;
				break;
			}
			if (empty < 0 && g_pending[i].client == nullptr)
				empty = i;
		}
		if (slot < 0)
			slot = empty >= 0 ? empty : 0;
		g_pending[slot].client = self;
		g_pending[slot].data = *data;
		g_pending[slot].frames = frames;
		ReleaseSRWLockExclusive(&g_pendingLock);
	}
	return hr;
}

HRESULT STDMETHODCALLTYPE WineReleaseBufferHook(IAudioRenderClient* self, UINT32 frames, DWORD flags)
{
	ReleaseBufferFn original = reinterpret_cast<ReleaseBufferFn>(g_wineHook.originalReleaseBuffer);
	uint8_t* data = nullptr;
	UINT32 maxFrames = 0;
	AcquireSRWLockExclusive(&g_pendingLock);
	for (int i = 0; i < 8; ++i)
	{
		if (g_pending[i].client == self)
		{
			data = g_pending[i].data;
			maxFrames = g_pending[i].frames;
			break;
		}
	}
	ReleaseSRWLockExclusive(&g_pendingLock);

	if (frames > 0 && g_wineHook.blockAlign > 0)
	{
		const UINT32 count = maxFrames > 0 && frames > maxFrames ? maxFrames : frames;
		const size_t bytes = static_cast<size_t>(count) * g_wineHook.blockAlign;
		if (bytes > 0)
		{
			int64_t qpc = QpcNow();
			if (g_wineHook.sampleRate > 0)
			{
				LARGE_INTEGER freq = {};
				QueryPerformanceFrequency(&freq);
				if (freq.QuadPart > 0)
				{
					// The buffer was filled over its playback duration; timestamp its first sample.
					const int64_t ticks = static_cast<int64_t>((static_cast<double>(count) * static_cast<double>(freq.QuadPart)) /
						static_cast<double>(g_wineHook.sampleRate));
					qpc -= ticks;
				}
			}
			if ((flags & AUDCLNT_BUFFERFLAGS_SILENT) != 0 || data == nullptr)
				AudioCapture::Instance().PushAudio(nullptr, bytes, qpc);
			else
				AudioCapture::Instance().PushAudio(data, bytes, qpc);
		}
	}
	if (original == nullptr)
		return E_FAIL;
	return original(self, frames, flags);
}

bool IsSameIid(REFIID a, REFIID b)
{
	return std::memcmp(&a, &b, sizeof(GUID)) == 0;
}

class ActivateHandler final : public IActivateAudioInterfaceCompletionHandler
{
public:
	LONG refCount = 1;
	HANDLE event = nullptr;
	HRESULT result = E_PENDING;
	IAudioClient* client = nullptr;

	ActivateHandler()
	{
		event = CreateEventW(nullptr, TRUE, FALSE, nullptr);
	}

	~ActivateHandler()
	{
		if (client != nullptr)
			client->Release();
		if (event != nullptr)
			CloseHandle(event);
	}

	HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** ppv) override
	{
		if (ppv == nullptr)
			return E_POINTER;
		if (IsSameIid(riid, __uuidof(IUnknown)) || IsSameIid(riid, __uuidof(IActivateAudioInterfaceCompletionHandler)))
		{
			*ppv = static_cast<IActivateAudioInterfaceCompletionHandler*>(this);
			AddRef();
			return S_OK;
		}
		*ppv = nullptr;
		return E_NOINTERFACE;
	}

	ULONG STDMETHODCALLTYPE AddRef() override
	{
		return static_cast<ULONG>(InterlockedIncrement(&refCount));
	}

	ULONG STDMETHODCALLTYPE Release() override
	{
		const LONG value = InterlockedDecrement(&refCount);
		if (value == 0)
			delete this;
		return static_cast<ULONG>(value);
	}

	HRESULT STDMETHODCALLTYPE ActivateCompleted(IActivateAudioInterfaceAsyncOperation* operation) override
	{
		HRESULT activateHr = E_UNEXPECTED;
		IUnknown* unknown = nullptr;
		HRESULT hr = E_POINTER;
		if (operation != nullptr)
			hr = operation->GetActivateResult(&activateHr, &unknown);
		if (SUCCEEDED(hr) && SUCCEEDED(activateHr) && unknown != nullptr)
		{
			IAudioClient* audioClient = nullptr;
			if (SUCCEEDED(unknown->QueryInterface(__uuidof(IAudioClient), reinterpret_cast<void**>(&audioClient))) &&
				audioClient != nullptr)
			{
				client = audioClient;
				result = S_OK;
			}
			else
			{
				result = E_NOINTERFACE;
			}
		}
		else
		{
			result = FAILED(activateHr) ? activateHr : hr;
		}
		if (unknown != nullptr)
			unknown->Release();
		if (event != nullptr)
			SetEvent(event);
		return S_OK;
	}
};

std::string FormatHex(HRESULT hr)
{
	char buf[32];
	std::snprintf(buf, sizeof(buf), "0x%08lX", static_cast<unsigned long>(hr));
	return std::string(buf);
}

bool InitComForThread()
{
	const HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
	return SUCCEEDED(hr) || hr == RPC_E_CHANGED_MODE;
}
}

const WAVEFORMATEX* AudioFormat::Wfx() const
{
	if (raw.size() < sizeof(WAVEFORMATEX))
		return nullptr;
	return reinterpret_cast<const WAVEFORMATEX*>(raw.data());
}

uint16_t AudioFormat::Tag() const
{
	const WAVEFORMATEX* w = Wfx();
	return w != nullptr ? w->wFormatTag : 0;
}

uint16_t AudioFormat::Channels() const
{
	const WAVEFORMATEX* w = Wfx();
	return w != nullptr ? w->nChannels : 0;
}

uint32_t AudioFormat::SampleRate() const
{
	const WAVEFORMATEX* w = Wfx();
	return w != nullptr ? w->nSamplesPerSec : 0;
}

uint16_t AudioFormat::BlockAlign() const
{
	const WAVEFORMATEX* w = Wfx();
	return w != nullptr ? w->nBlockAlign : 0;
}

uint16_t AudioFormat::BitsPerSample() const
{
	const WAVEFORMATEX* w = Wfx();
	return w != nullptr ? w->wBitsPerSample : 0;
}

bool AudioFormat::Valid() const
{
	const WAVEFORMATEX* w = Wfx();
	return w != nullptr && w->nChannels > 0 && w->nSamplesPerSec > 0 && w->nBlockAlign > 0;
}

std::string AudioFormat::Describe() const
{
	const WAVEFORMATEX* w = Wfx();
	if (w == nullptr)
		return "unknown";
	char buf[128];
	std::snprintf(buf, sizeof(buf), "tag=%u ch=%u rate=%lu bits=%u block=%u", static_cast<unsigned>(w->wFormatTag),
		static_cast<unsigned>(w->nChannels), static_cast<unsigned long>(w->nSamplesPerSec),
		static_cast<unsigned>(w->wBitsPerSample), static_cast<unsigned>(w->nBlockAlign));
	return std::string(buf);
}

AudioFormat AudioFormat::FromWfx(const WAVEFORMATEX* wfx, size_t extraBytes)
{
	AudioFormat fmt;
	if (wfx == nullptr)
		return fmt;
	const size_t headerSize = sizeof(WAVEFORMATEX);
	const size_t cb = wfx->cbSize;
	const size_t total = headerSize + (extraBytes >= cb ? extraBytes : cb);
	fmt.raw.resize(total);
	std::memcpy(fmt.raw.data(), wfx, total);
	return fmt;
}

AudioCapture& AudioCapture::Instance()
{
	static AudioCapture instance;
	return instance;
}

bool AudioCapture::EnsureWineHook(std::string& outError)
{
	if (g_wineHook.installed)
		return true;
	if (!InitComForThread())
	{
		outError = Tr("audio.coinit_failed");
		return false;
	}
	IMMDeviceEnumerator* enumerator = nullptr;
	HRESULT hr = CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
		__uuidof(IMMDeviceEnumerator), reinterpret_cast<void**>(&enumerator));
	if (FAILED(hr) || enumerator == nullptr)
	{
		outError = Trf("audio.mmdevice_enumerator_failed", FormatHex(hr).c_str());
		return false;
	}
	IMMDevice* device = nullptr;
	hr = enumerator->GetDefaultAudioEndpoint(eRender, eConsole, &device);
	if (FAILED(hr) || device == nullptr)
	{
		enumerator->Release();
		outError = Trf("audio.default_endpoint_failed", FormatHex(hr).c_str());
		return false;
	}
	IAudioClient* client = nullptr;
	hr = device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, reinterpret_cast<void**>(&client));
	if (FAILED(hr) || client == nullptr)
	{
		device->Release();
		enumerator->Release();
		outError = Trf("audio.device_activate_failed", FormatHex(hr).c_str());
		return false;
	}
	WAVEFORMATEX* mix = nullptr;
	hr = client->GetMixFormat(&mix);
	if (FAILED(hr) || mix == nullptr)
	{
		client->Release();
		device->Release();
		enumerator->Release();
		outError = Trf("audio.mix_format_failed", FormatHex(hr).c_str());
		return false;
	}
	AudioFormat format = AudioFormat::FromWfx(mix);
	CoTaskMemFree(mix);
	hr = client->Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 100000, 0,
		const_cast<WAVEFORMATEX*>(format.Wfx()), nullptr);
	if (FAILED(hr))
	{
		client->Release();
		device->Release();
		enumerator->Release();
		outError = Trf("audio.init_helper_failed", FormatHex(hr).c_str());
		return false;
	}
	IAudioRenderClient* render = nullptr;
	hr = client->GetService(__uuidof(IAudioRenderClient), reinterpret_cast<void**>(&render));
	if (FAILED(hr) || render == nullptr)
	{
		client->Release();
		device->Release();
		enumerator->Release();
		outError = Trf("audio.get_render_client_failed", FormatHex(hr).c_str());
		return false;
	}

	void** vtable = *reinterpret_cast<void***>(render);
	g_wineHook.vtable = vtable;
	g_wineHook.originalGetBuffer = vtable[3];
	g_wineHook.originalReleaseBuffer = vtable[4];
	g_wineHook.mixFormat = format;
	g_wineHook.blockAlign = format.BlockAlign();
	g_wineHook.sampleRate = format.SampleRate();

	const uintptr_t start = reinterpret_cast<uintptr_t>(&vtable[3]);
	const uintptr_t pageStart = start & ~static_cast<uintptr_t>(0xFFF);
	const SIZE_T protectSize = (start + sizeof(void*) * 2) - pageStart;
	DWORD oldProtect = 0;
	if (!VirtualProtect(reinterpret_cast<void*>(pageStart), protectSize, PAGE_EXECUTE_READWRITE, &oldProtect))
	{
		render->Release();
		client->Release();
		device->Release();
		enumerator->Release();
		outError = Tr("audio.vtable_protect_failed");
		return false;
	}
	vtable[3] = reinterpret_cast<void*>(&WineGetBufferHook);
	vtable[4] = reinterpret_cast<void*>(&WineReleaseBufferHook);
	DWORD ignored = 0;
	VirtualProtect(reinterpret_cast<void*>(pageStart), protectSize, oldProtect, &ignored);

	render->Release();
	client->Release();
	device->Release();
	enumerator->Release();

	AcquireSRWLockExclusive(&g_pendingLock);
	std::memset(g_pending, 0, sizeof(g_pending));
	ReleaseSRWLockExclusive(&g_pendingLock);
	g_wineHook.installed = true;
	return true;
}

void AudioCapture::RestoreWineHook()
{
	if (!g_wineHook.installed)
		return;
	g_wineHook.installed = false;
	void** vtable = g_wineHook.vtable;
	if (vtable == nullptr)
		return;
	const uintptr_t start = reinterpret_cast<uintptr_t>(&vtable[3]);
	const uintptr_t pageStart = start & ~static_cast<uintptr_t>(0xFFF);
	const SIZE_T protectSize = (start + sizeof(void*) * 2) - pageStart;
	DWORD oldProtect = 0;
	if (!VirtualProtect(reinterpret_cast<void*>(pageStart), protectSize, PAGE_EXECUTE_READWRITE, &oldProtect))
		return;
	vtable[3] = g_wineHook.originalGetBuffer;
	vtable[4] = g_wineHook.originalReleaseBuffer;
	DWORD ignored = 0;
	VirtualProtect(reinterpret_cast<void*>(pageStart), protectSize, oldProtect, &ignored);
	g_wineHook.vtable = nullptr;
}

bool AudioCapture::StartWine(std::string& outError)
{
	if (!EnsureWineHook(outError))
		return false;
	currentFormat_ = g_wineHook.mixFormat;
	if (!currentFormat_.Valid())
	{
		outError = Tr("audio.invalid_mix_format");
		return false;
	}
	currentDesc_ = Tr("audio.desc_wine");
	currentOnlyGame_ = true;
	active_ = true;
	mode_ = "wine";
	return true;
}

bool AudioCapture::StartProcessLoopback(std::string& outError)
{
	HMODULE mm = GetModuleHandleA("mmdevapi.dll");
	if (mm == nullptr)
		mm = LoadLibraryA("mmdevapi.dll");
	if (mm == nullptr)
	{
		outError = Tr("audio.mmdevapi_load_failed");
		return false;
	}
	ActivateAudioInterfaceAsyncFn activateAsync =
		reinterpret_cast<ActivateAudioInterfaceAsyncFn>(GetProcAddress(mm, "ActivateAudioInterfaceAsync"));
	if (activateAsync == nullptr)
		activateAsync = reinterpret_cast<ActivateAudioInterfaceAsyncFn>(GetProcAddress(mm, "_ActivateAudioInterfaceAsync@20"));
	if (activateAsync == nullptr)
	{
		outError = Tr("audio.activate_async_unavailable");
		return false;
	}

	MrAudioActivationParams params = {};
	params.ActivationType = MR_AUDIO_ACTIVATION_PROCESS_LOOPBACK;
	params.ProcessLoopbackParams.TargetProcessId = GetCurrentProcessId();
	params.ProcessLoopbackParams.ProcessLoopbackMode = MR_PROCESS_LOOPBACK_INCLUDE_TARGET_PROCESS_TREE;

	PROPVARIANT pv = {};
	pv.vt = VT_BLOB;
	pv.blob.cbSize = sizeof(params);
	pv.blob.pBlobData = reinterpret_cast<BYTE*>(&params);

	ActivateHandler* handler = new ActivateHandler();
	if (handler->event == nullptr)
	{
		handler->Release();
		outError = Tr("audio.create_event_failed");
		return false;
	}
	IActivateAudioInterfaceAsyncOperation* operation = nullptr;
	HRESULT hr = activateAsync(MR_VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, __uuidof(IAudioClient), &pv, handler, &operation);
	if (FAILED(hr))
	{
		if (operation != nullptr)
			operation->Release();
		handler->Release();
		outError = Trf("audio.activate_async_failed", FormatHex(hr).c_str());
		return false;
	}
	const DWORD waited = WaitForSingleObject(handler->event, 4000);
	if (waited != WAIT_OBJECT_0)
	{
		if (operation != nullptr)
			operation->Release();
		handler->Release();
		outError = Tr("audio.process_loopback_timeout");
		return false;
	}
	if (FAILED(handler->result) || handler->client == nullptr)
	{
		const HRESULT r = handler->result;
		if (operation != nullptr)
			operation->Release();
		handler->Release();
		outError = Trf("audio.process_loopback_rejected", FormatHex(r).c_str());
		return false;
	}
	IAudioClient* client = handler->client;
	client->AddRef();
	if (operation != nullptr)
		operation->Release();
	handler->Release();

	WAVEFORMATEX wfx = {};
	wfx.wFormatTag = WAVE_FORMAT_PCM;
	wfx.nChannels = 2;
	wfx.nSamplesPerSec = 48000;
	wfx.wBitsPerSample = 16;
	wfx.nBlockAlign = 4;
	wfx.nAvgBytesPerSec = 48000 * 4;
	wfx.cbSize = 0;

	const DWORD flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM |
		AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
	hr = client->Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &wfx, nullptr);
	if (FAILED(hr))
	{
		client->Release();
		outError = Trf("audio.process_init_failed", FormatHex(hr).c_str());
		return false;
	}
	IAudioCaptureClient* capture = nullptr;
	hr = client->GetService(__uuidof(IAudioCaptureClient), reinterpret_cast<void**>(&capture));
	if (FAILED(hr) || capture == nullptr)
	{
		client->Release();
		outError = Trf("audio.get_capture_client_failed", FormatHex(hr).c_str());
		return false;
	}
	HANDLE ev = CreateEventW(nullptr, FALSE, FALSE, nullptr);
	if (ev == nullptr || FAILED(client->SetEventHandle(ev)))
	{
		if (ev != nullptr)
			CloseHandle(ev);
		capture->Release();
		client->Release();
		outError = Tr("audio.set_event_failed");
		return false;
	}
	hr = client->Start();
	if (FAILED(hr))
	{
		CloseHandle(ev);
		capture->Release();
		client->Release();
		outError = Trf("audio.process_start_failed", FormatHex(hr).c_str());
		return false;
	}

	captureEvent_ = ev;
	audioClient_ = client;
	audioCapture_ = capture;
	currentFormat_ = AudioFormat::FromWfx(&wfx);
	currentBlockAlign_ = wfx.nBlockAlign;
	currentDesc_ = Tr("audio.desc_process_loopback");
	currentOnlyGame_ = true;
	return true;
}

bool AudioCapture::StartDeviceLoopback(std::string& outError)
{
	IMMDeviceEnumerator* enumerator = nullptr;
	HRESULT hr = CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
		__uuidof(IMMDeviceEnumerator), reinterpret_cast<void**>(&enumerator));
	if (FAILED(hr) || enumerator == nullptr)
	{
		outError = Trf("audio.mmdevice_enumerator_failed", FormatHex(hr).c_str());
		return false;
	}
	IMMDevice* device = nullptr;
	hr = enumerator->GetDefaultAudioEndpoint(eRender, eConsole, &device);
	if (FAILED(hr) || device == nullptr)
	{
		enumerator->Release();
		outError = Trf("audio.default_endpoint_failed", FormatHex(hr).c_str());
		return false;
	}
	IAudioClient* client = nullptr;
	hr = device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, reinterpret_cast<void**>(&client));
	if (FAILED(hr) || client == nullptr)
	{
		device->Release();
		enumerator->Release();
		outError = Trf("audio.device_activate_failed", FormatHex(hr).c_str());
		return false;
	}
	WAVEFORMATEX* mix = nullptr;
	hr = client->GetMixFormat(&mix);
	if (FAILED(hr) || mix == nullptr)
	{
		client->Release();
		device->Release();
		enumerator->Release();
		outError = Trf("audio.mix_format_failed", FormatHex(hr).c_str());
		return false;
	}
	AudioFormat format = AudioFormat::FromWfx(mix);
	CoTaskMemFree(mix);
	hr = client->Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
		2000000, 0, const_cast<WAVEFORMATEX*>(format.Wfx()), nullptr);
	if (FAILED(hr))
	{
		client->Release();
		device->Release();
		enumerator->Release();
		outError = Trf("audio.device_init_failed", FormatHex(hr).c_str());
		return false;
	}
	IAudioCaptureClient* capture = nullptr;
	hr = client->GetService(__uuidof(IAudioCaptureClient), reinterpret_cast<void**>(&capture));
	if (FAILED(hr) || capture == nullptr)
	{
		client->Release();
		device->Release();
		enumerator->Release();
		outError = Trf("audio.get_capture_client_failed", FormatHex(hr).c_str());
		return false;
	}
	HANDLE ev = CreateEventW(nullptr, FALSE, FALSE, nullptr);
	if (ev == nullptr || FAILED(client->SetEventHandle(ev)))
	{
		if (ev != nullptr)
			CloseHandle(ev);
		capture->Release();
		client->Release();
		device->Release();
		enumerator->Release();
		outError = Tr("audio.set_event_failed");
		return false;
	}
	hr = client->Start();
	if (FAILED(hr))
	{
		CloseHandle(ev);
		capture->Release();
		client->Release();
		device->Release();
		enumerator->Release();
		outError = Trf("audio.device_start_failed", FormatHex(hr).c_str());
		return false;
	}

	device->Release();
	enumerator->Release();
	captureEvent_ = ev;
	audioClient_ = client;
	audioCapture_ = capture;
	currentFormat_ = format;
	currentBlockAlign_ = format.BlockAlign();
	currentDesc_ = Tr("audio.desc_system");
	currentOnlyGame_ = false;
	return true;
}

void AudioCapture::CaptureLoop()
{
	while (running_)
	{
		const DWORD wait = WaitForSingleObject(captureEvent_, 100);
		if (!running_)
			break;
		if (wait != WAIT_OBJECT_0 && wait != WAIT_TIMEOUT)
			break;
		while (running_ && audioCapture_ != nullptr)
		{
			BYTE* data = nullptr;
			UINT32 frames = 0;
			DWORD flags = 0;
			const HRESULT hr = audioCapture_->GetBuffer(&data, &frames, &flags, nullptr, nullptr);
			if (hr == AUDCLNT_S_BUFFER_EMPTY)
				break;
			if (FAILED(hr))
			{
				if (hr == AUDCLNT_E_DEVICE_INVALIDATED)
					LogWarn("audio: device invalidated during capture");
				break;
			}
			const size_t bytes = static_cast<size_t>(frames) * currentBlockAlign_;
			if (frames > 0)
			{
				if ((flags & AUDCLNT_BUFFERFLAGS_SILENT) != 0)
					PushAudio(nullptr, bytes, QpcNow());
				else
					PushAudio(data, bytes, QpcNow());
				audioCapture_->ReleaseBuffer(frames);
			}
			else
			{
				break;
			}
		}
	}
}

bool AudioCapture::StartWindows(std::string& outError)
{
	if (!InitComForThread())
	{
		outError = Tr("audio.coinit_failed");
		return false;
	}
	std::string processErr;
	if (StartProcessLoopback(processErr))
	{
		mode_ = "windows-process";
		return true;
	}
	LogWarn("audio: process loopback unavailable (%s); using device loopback", processErr.c_str());
	std::string deviceErr;
	if (StartDeviceLoopback(deviceErr))
	{
		mode_ = "windows-device";
		return true;
	}
	outError = processErr + "; " + deviceErr;
	return false;
}

bool AudioCapture::Start(AudioSink* sink, AudioFormat& outFormat, std::string& outDesc, bool& outOnlyGame, std::string& outError)
{
	if (sink == nullptr)
	{
		outError = Tr("audio.null_sink");
		return false;
	}
	if (!syncInited_)
	{
		InitializeCriticalSection(&sinkLock_);
		syncInited_ = true;
	}
	if (active_)
	{
		outError = Tr("audio.already_active");
		return false;
	}
	outError.clear();
	audioClient_ = nullptr;
	audioCapture_ = nullptr;
	captureEvent_ = nullptr;
	captureThread_ = nullptr;
	running_ = false;
	bool ok = false;
	if (g_isWine)
		ok = StartWine(outError);
	else
		ok = StartWindows(outError);
	if (!ok)
	{
		if (audioCapture_ != nullptr)
		{
			audioCapture_->Release();
			audioCapture_ = nullptr;
		}
		if (audioClient_ != nullptr)
		{
			audioClient_->Release();
			audioClient_ = nullptr;
		}
		if (captureEvent_ != nullptr)
		{
			CloseHandle(captureEvent_);
			captureEvent_ = nullptr;
		}
		return false;
	}

	EnterCriticalSection(&sinkLock_);
	sink_ = sink;
	LeaveCriticalSection(&sinkLock_);

	if (!g_isWine)
	{
		running_ = true;
		captureThread_ = CreateThread(nullptr, 0, &AudioCapture::CaptureThreadProc, this, 0, nullptr);
		if (captureThread_ == nullptr)
		{
			running_ = false;
			outError = Tr("audio.create_thread_failed");
			Stop();
			return false;
		}
	}

	outFormat = currentFormat_;
	outDesc = currentDesc_;
	outOnlyGame = currentOnlyGame_;
	LogInfo("audio: capture started (%s, %s, game only=%s)", currentDesc_.c_str(),
		currentFormat_.Describe().c_str(), currentOnlyGame_ ? "yes" : "no");
	return true;
}

DWORD WINAPI AudioCapture::CaptureThreadProc(LPVOID param)
{
	// WASAPI interfaces are apartment-bound; initialize COM (MTA) on the capture thread as well.
	const HRESULT comHr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
	static_cast<AudioCapture*>(param)->CaptureLoop();
	if (SUCCEEDED(comHr))
		CoUninitialize();
	return 0;
}

void AudioCapture::Stop()
{
	if (!active_ && sink_ == nullptr && captureThread_ == nullptr)
		return;
	active_ = false;
	if (!g_isWine && syncInited_)
	{
		running_ = false;
		if (captureEvent_ != nullptr)
			SetEvent(captureEvent_);
		if (captureThread_ != nullptr)
		{
			WaitForSingleObject(captureThread_, 3000);
			CloseHandle(captureThread_);
			captureThread_ = nullptr;
		}
		if (audioClient_ != nullptr)
		{
			audioClient_->Stop();
			audioClient_->Release();
			audioClient_ = nullptr;
		}
		if (audioCapture_ != nullptr)
		{
			audioCapture_->Release();
			audioCapture_ = nullptr;
		}
		if (captureEvent_ != nullptr)
		{
			CloseHandle(captureEvent_);
			captureEvent_ = nullptr;
		}
	}
	if (syncInited_)
	{
		EnterCriticalSection(&sinkLock_);
		sink_ = nullptr;
		LeaveCriticalSection(&sinkLock_);
	}
	mode_.clear();
	LogInfo("audio: capture stopped");
}

void AudioCapture::Shutdown()
{
	Stop();
	RestoreWineHook();
}

void AudioCapture::PushAudio(const uint8_t* data, size_t bytes, int64_t qpc)
{
	if (!active_ || bytes == 0 || !syncInited_)
		return;
	EnterCriticalSection(&sinkLock_);
	AudioSink* sink = sink_;
	if (active_ && sink != nullptr)
		sink->OnAudioData(data, bytes, qpc);
	LeaveCriticalSection(&sinkLock_);
}
