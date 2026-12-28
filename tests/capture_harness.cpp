// End-to-end capture test for MatchRecorderCore.dll without the game: a fake
// D3D9 device (vtable-based, backbuffer 1920x1080) + a DirectSound8 tone drive
// the real Present hook, the recorder pipeline (downscale/readback/x264/AAC),
// the controller state machine and the final remux. Run under Wine/Proton.
//
// Usage: capture_harness.exe [duracao_s] [qualidade] [fps] [formato] [encode]
//        padrao: 6 leve 60 mp4 copy
#include <windows.h>
#include <d3d9.h>
#include <dsound.h>

#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <ctime>
#include <string>
#include <vector>

#include "AddonApi.h"

typedef bool(__stdcall* InitFn)(const Uni2AddonHost*, const char*);
typedef void(__stdcall* ShutdownFn)();
typedef HRESULT(STDMETHODCALLTYPE* PresentFn)(void*, const RECT*, const RECT*, HWND, const RGNDATA*);

static std::string g_baseDir, g_workDir, g_addonDir, g_replayDir, g_outDir;

// --------------------------- fake D3D9 device ---------------------------

struct FakeSurface
{
	void** vtbl;
	LONG refs;
	UINT width;
	UINT height;
	D3DFORMAT format;
	D3DPOOL pool;
	std::vector<uint8_t> pixels;
};

static void* g_devVtbl[120];
static void* g_surfVtbl[20];
static void* g_presentDetour = nullptr;
static void* g_frameCb = nullptr;

struct FakeDevice
{
	void** vtbl;
	LONG refs;
	FakeSurface* backbuffer;
	UINT width;
	UINT height;
	UINT frameIndex;
};

static FakeDevice g_device;
static FakeSurface g_backbuffer;
static std::vector<uint8_t> g_pattern;
static volatile LONG g_presentCalls = 0;
static volatile LONG g_stretchCalls = 0;
static volatile LONG g_readbackCalls = 0;
static bool g_failStretch = false;
static bool g_failBbReadback = false;

static HRESULT __stdcall Stub_NotImpl() { return E_NOTIMPL; }
static ULONG __stdcall Stub_Release() { return 0; }
static ULONG __stdcall Stub_AddRef() { return 1; }

static void InitVtables()
{
	for (auto& p : g_devVtbl)
		p = reinterpret_cast<void*>(&Stub_NotImpl);
	for (auto& p : g_surfVtbl)
		p = reinterpret_cast<void*>(&Stub_NotImpl);
}

static HRESULT __stdcall Surf_QI(void* self, REFIID, void** ppv)
{
	if (ppv == nullptr)
		return E_POINTER;
	*ppv = self;
	InterlockedIncrement(&static_cast<FakeSurface*>(self)->refs);
	return S_OK;
}
static ULONG __stdcall Surf_AddRef(void* self) { return static_cast<ULONG>(InterlockedIncrement(&static_cast<FakeSurface*>(self)->refs)); }
static ULONG __stdcall Surf_Release(void* self)
{
	FakeSurface* s = static_cast<FakeSurface*>(self);
	LONG r = InterlockedDecrement(&s->refs);
	if (r == 0)
	{
		delete s;
		return 0;
	}
	return static_cast<ULONG>(r);
}
static HRESULT __stdcall Surf_GetDesc(void* self, D3DSURFACE_DESC* d)
{
	FakeSurface* s = static_cast<FakeSurface*>(self);
	if (d == nullptr)
		return E_POINTER;
	std::memset(d, 0, sizeof(*d));
	d->Format = s->format;
	d->Type = D3DRTYPE_SURFACE;
	d->Usage = 0;
	d->Pool = s->pool;
	d->MultiSampleType = D3DMULTISAMPLE_NONE;
	d->MultiSampleQuality = 0;
	d->Width = s->width;
	d->Height = s->height;
	return S_OK;
}
static HRESULT __stdcall Surf_LockRect(void* self, D3DLOCKED_RECT* lr, const RECT*, DWORD)
{
	FakeSurface* s = static_cast<FakeSurface*>(self);
	if (lr == nullptr)
		return E_POINTER;
	lr->Pitch = static_cast<INT>(s->width * 4);
	lr->pBits = s->pixels.empty() ? nullptr : s->pixels.data();
	return lr->pBits != nullptr ? S_OK : E_FAIL;
}
static HRESULT __stdcall Surf_UnlockRect(void*) { return S_OK; }

static FakeSurface* MakeSurface(UINT w, UINT h, D3DFORMAT fmt, D3DPOOL pool)
{
	FakeSurface* s = new FakeSurface();
	s->vtbl = g_surfVtbl;
	s->refs = 1;
	s->width = w;
	s->height = h;
	s->format = fmt;
	s->pool = pool;
	s->pixels.assign(static_cast<size_t>(w) * h * 4, 0);
	return s;
}

static void FillFrame(FakeDevice* dev)
{
	std::memcpy(g_backbuffer.pixels.data(), g_pattern.data(), g_pattern.size());
	// Moving box so encoded frames change over time.
	const UINT box = 160;
	const UINT x0 = (dev->frameIndex * 12) % (dev->width - box);
	const UINT y0 = (dev->frameIndex * 5) % (dev->height - box);
	for (UINT y = 0; y < box; ++y)
	{
		uint8_t* row = g_backbuffer.pixels.data() + (static_cast<size_t>(y0 + y) * dev->width + x0) * 4;
		for (UINT x = 0; x < box; ++x)
		{
			row[x * 4 + 0] = 0x30;
			row[x * 4 + 1] = 0xF0;
			row[x * 4 + 2] = 0xF0;
			row[x * 4 + 3] = 0xFF;
		}
	}
	dev->frameIndex++;
}

static HRESULT __stdcall Dev_QI(void* self, REFIID, void** ppv)
{
	if (ppv == nullptr)
		return E_POINTER;
	*ppv = self;
	return S_OK;
}
static ULONG __stdcall Dev_AddRef(void*) { return 1; }
static ULONG __stdcall Dev_Release(void*) { return 0; }

static HRESULT __stdcall Dev_FakePresent(void* self, const RECT*, const RECT*, HWND, const RGNDATA*)
{
	FakeDevice* dev = static_cast<FakeDevice*>(self);
	if (dev != &g_device)
		return D3DERR_INVALIDCALL;
	FillFrame(dev);
	InterlockedIncrement(&g_presentCalls);
	return D3D_OK;
}

static HRESULT __stdcall Dev_GetBackBuffer(void* self, UINT, UINT, D3DBACKBUFFER_TYPE, FakeSurface** out)
{
	FakeDevice* dev = static_cast<FakeDevice*>(self);
	if (out == nullptr || dev != &g_device)
		return D3DERR_INVALIDCALL;
	*out = &g_backbuffer;
	InterlockedIncrement(&g_backbuffer.refs);
	return D3D_OK;
}

static HRESULT __stdcall Dev_CreateRenderTarget(void*, UINT w, UINT h, D3DFORMAT fmt, D3DMULTISAMPLE_TYPE, DWORD, WINBOOL,
	FakeSurface** out, HANDLE*)
{
	if (out == nullptr)
		return D3DERR_INVALIDCALL;
	*out = MakeSurface(w, h, fmt, D3DPOOL_DEFAULT);
	return D3D_OK;
}

static HRESULT __stdcall Dev_CreateOffscreenPlainSurface(void*, UINT w, UINT h, D3DFORMAT fmt, D3DPOOL pool,
	FakeSurface** out, HANDLE*)
{
	if (out == nullptr)
		return D3DERR_INVALIDCALL;
	*out = MakeSurface(w, h, fmt, pool);
	return D3D_OK;
}

static HRESULT __stdcall Dev_StretchRect(void*, FakeSurface* src, const RECT*, FakeSurface* dst, const RECT*,
	D3DTEXTUREFILTERTYPE)
{
	if (g_failStretch)
		return E_FAIL;
	if (src == nullptr || dst == nullptr || src->pixels.empty() || dst->pixels.empty())
		return D3DERR_INVALIDCALL;
	InterlockedIncrement(&g_stretchCalls);
	const UINT sw = src->width, sh = src->height, dw = dst->width, dh = dst->height;
	if (sw == dw && sh == dh)
	{
		std::memcpy(dst->pixels.data(), src->pixels.data(), dst->pixels.size());
		return D3D_OK;
	}
	std::vector<UINT> xmap(dw);
	for (UINT x = 0; x < dw; ++x)
		xmap[x] = (x * sw) / dw;
	for (UINT y = 0; y < dh; ++y)
	{
		const uint8_t* srow = src->pixels.data() + static_cast<size_t>((y * sh) / dh) * sw * 4;
		uint8_t* drow = dst->pixels.data() + static_cast<size_t>(y) * dw * 4;
		for (UINT x = 0; x < dw; ++x)
		{
			const uint8_t* sp = srow + static_cast<size_t>(xmap[x]) * 4;
			drow[x * 4 + 0] = sp[0];
			drow[x * 4 + 1] = sp[1];
			drow[x * 4 + 2] = sp[2];
			drow[x * 4 + 3] = sp[3];
		}
	}
	return D3D_OK;
}

static HRESULT __stdcall Dev_GetRenderTargetData(void*, FakeSurface* rt, FakeSurface* dest)
{
	if (g_failBbReadback && rt == &g_backbuffer)
		return E_FAIL;
	if (rt == nullptr || dest == nullptr || dest->pixels.size() < rt->pixels.size())
		return D3DERR_INVALIDCALL;
	InterlockedIncrement(&g_readbackCalls);
	std::memcpy(dest->pixels.data(), rt->pixels.data(), rt->pixels.size());
	return D3D_OK;
}

static void InitFakeDevice(UINT width, UINT height)
{
	InitVtables();
	g_devVtbl[0] = reinterpret_cast<void*>(&Dev_QI);
	g_devVtbl[1] = reinterpret_cast<void*>(&Dev_AddRef);
	g_devVtbl[2] = reinterpret_cast<void*>(&Dev_Release);
	g_devVtbl[17] = reinterpret_cast<void*>(&Dev_FakePresent);
	g_devVtbl[18] = reinterpret_cast<void*>(&Dev_GetBackBuffer);
	g_devVtbl[28] = reinterpret_cast<void*>(&Dev_CreateRenderTarget);
	g_devVtbl[32] = reinterpret_cast<void*>(&Dev_GetRenderTargetData);
	g_devVtbl[34] = reinterpret_cast<void*>(&Dev_StretchRect);
	g_devVtbl[36] = reinterpret_cast<void*>(&Dev_CreateOffscreenPlainSurface);

	g_surfVtbl[0] = reinterpret_cast<void*>(&Surf_QI);
	g_surfVtbl[1] = reinterpret_cast<void*>(&Surf_AddRef);
	g_surfVtbl[2] = reinterpret_cast<void*>(&Surf_Release);
	g_surfVtbl[13] = reinterpret_cast<void*>(&Surf_LockRect);
	g_surfVtbl[14] = reinterpret_cast<void*>(&Surf_UnlockRect);
	g_surfVtbl[12] = reinterpret_cast<void*>(&Surf_GetDesc);

	std::memset(&g_device, 0, sizeof(g_device));
	g_device.vtbl = g_devVtbl;
	g_device.refs = 1;
	g_device.width = width;
	g_device.height = height;
	// backbuffer is stack/global: custom refcount handling is not needed, it never dies.

	std::memset(static_cast<void*>(&g_backbuffer), 0, sizeof(g_backbuffer));
	g_backbuffer.vtbl = g_surfVtbl;
	g_backbuffer.refs = 1;
	g_backbuffer.width = width;
	g_backbuffer.height = height;
	g_backbuffer.format = D3DFMT_A8R8G8B8;
	g_backbuffer.pool = D3DPOOL_DEFAULT;
	g_backbuffer.pixels.assign(static_cast<size_t>(width) * height * 4, 0);
	g_device.backbuffer = &g_backbuffer;

	g_pattern.assign(static_cast<size_t>(width) * height * 4, 0);
	for (UINT y = 0; y < height; ++y)
	{
		uint8_t* row = g_pattern.data() + static_cast<size_t>(y) * width * 4;
		for (UINT x = 0; x < width; ++x)
		{
			row[x * 4 + 0] = static_cast<uint8_t>((x * 255) / width);
			row[x * 4 + 1] = static_cast<uint8_t>((y * 255) / height);
			row[x * 4 + 2] = static_cast<uint8_t>(((x >> 3) ^ (y >> 3)) & 0xFF);
			row[x * 4 + 3] = 0xFF;
		}
	}
}

// --------------------------- fake host ---------------------------

static std::string ForJson(const std::string& path)
{
	std::string out = path;
	for (char& c : out)
	{
		if (c == '\\')
			c = '/';
	}
	return out;
}

static void WriteText(const std::string& path, const std::string& text)
{
	HANDLE h = CreateFileA(path.c_str(), GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_ALWAYS,
		FILE_ATTRIBUTE_NORMAL, nullptr);
	if (h == INVALID_HANDLE_VALUE)
	{
		printf("!! WriteText failed %s (%lu)\n", path.c_str(), GetLastError());
		return;
	}
	DWORD written = 0;
	WriteFile(h, text.data(), static_cast<DWORD>(text.size()), &written, nullptr);
	CloseHandle(h);
}

static std::string ReadText(const std::string& path)
{
	HANDLE h = CreateFileA(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING,
		FILE_ATTRIBUTE_NORMAL, nullptr);
	if (h == INVALID_HANDLE_VALUE)
		return std::string();
	char buf[65536];
	DWORD got = 0;
	std::string out;
	while (ReadFile(h, buf, sizeof(buf), &got, nullptr) && got > 0)
		out.append(buf, buf + got);
	CloseHandle(h);
	return out;
}

static void __stdcall LogCb(int level, const char* msg)
{
	printf("[hostlog:%d] %s\n", level, msg != nullptr ? msg : "");
	fflush(stdout);
}
static void __stdcall RegisterFrameCb(void(__stdcall* cb)(void*), void*)
{
	g_frameCb = reinterpret_cast<void*>(cb);
}
static void __stdcall RegisterRenderCb(void(__stdcall*)(void*), void*) {}
static void __stdcall RegisterDeviceCb(void(__stdcall*)(void*), void(__stdcall*)(void*), void*) {}
static void* __stdcall GetD3D9Device() { return &g_device; }
static bool __stdcall SetHookEnabled(void*, bool) { return true; }

static bool __stdcall CreateHook(void* target, void* detour, void** original, const char* label)
{
	(void)label;
	if (target == g_devVtbl[17] && detour != nullptr && original != nullptr)
	{
		g_presentDetour = detour;
		*original = g_devVtbl[17]; // the detour calls this "original" (Dev_FakePresent)
		return true;
	}
	return false;
}

static bool __stdcall GetReplayFolder(char* out, size_t size)
{
	if (out == nullptr || size < g_replayDir.size() + 1)
		return false;
	std::memcpy(out, g_replayDir.c_str(), g_replayDir.size() + 1);
	return true;
}
static bool __stdcall SaveReplayRecord(const uint8_t*, size_t, const char*, const char*, const char*, char*, size_t)
{
	return false;
}

static std::string EventInner(int id, const char* type, const char* job, const std::string& payload)
{
	std::string s = "{\"id\":";
	s += std::to_string(id);
	s += ",\"type\":\"";
	s += type;
	s += "\",\"job\":\"";
	s += job;
	s += "\",\"clock\":";
	s += std::to_string(id) + ".0";
	s += ",\"time\":";
	s += std::to_string(time(nullptr));
	s += ",\"payload\":";
	s += payload;
	s += "}";
	return s;
}

static std::string StateJson(const std::string& events, const std::string& outputDir, const char* quality, int fps,
	const char* format, const char* encode)
{
	std::string s = "{";
	s += "\"proto\":1,\"session\":\"capture-test\",\"seq\":1,\"rev\":1,\"time_ms\":1234,\"clock\":1.0,"
		 "\"epoch\":0,\"scene\":1,\"scene_frames\":10,\"in_match\":true,\"online\":true,\"spectating\":false,"
		 "\"training\":false,\"phase\":\"idle\",\"job\":\"\",\"active\":{},\"events\":";
	s += events;
	s += ",\"cmd\":{},\"settings\":{\"enabled\":true,\"format\":\"";
	s += format;
	s += "\",\"encode\":\"";
	s += encode;
	s += "\",\"crf\":20,\"tail_sec\":0,\"output_dir\":\"";
	s += outputDir;
	s += "\",\"hud\":true,\"quality\":\"";
	s += quality;
	s += "\",\"fps\":";
	s += std::to_string(fps);
	s += "}}";
	return s;
}

// --------------------------- DirectSound tone ---------------------------

struct Tone
{
	IDirectSound8* ds = nullptr;
	IDirectSoundBuffer* sb = nullptr;

	bool Start()
	{
		if (FAILED(DirectSoundCreate8(nullptr, &ds, nullptr)) || ds == nullptr)
			return false;
		HWND hwnd = GetConsoleWindow();
		if (!hwnd)
			hwnd = CreateWindowA("STATIC", "x", 0, 0, 0, 10, 10, nullptr, nullptr, nullptr, nullptr);
		if (FAILED(ds->SetCooperativeLevel(hwnd, DSSCL_PRIORITY)))
			return false;
		WAVEFORMATEX wf = { WAVE_FORMAT_PCM, 2, 44100, 44100 * 4, 4, 16, 0 };
		DSBUFFERDESC bd = {};
		bd.dwSize = sizeof(bd);
		bd.dwFlags = DSBCAPS_GLOBALFOCUS | DSBCAPS_GETCURRENTPOSITION2;
		bd.dwBufferBytes = 44100 * 4;
		bd.lpwfxFormat = &wf;
		if (FAILED(ds->CreateSoundBuffer(&bd, &sb, nullptr)) || sb == nullptr)
			return false;
		void* p1 = nullptr;
		void* p2 = nullptr;
		DWORD b1 = 0, b2 = 0;
		if (FAILED(sb->Lock(0, bd.dwBufferBytes, &p1, &b1, &p2, &b2, 0)))
			return false;
		short* s = static_cast<short*>(p1);
		for (DWORD i = 0; i < b1 / 2; ++i)
		{
			const double t = static_cast<double>(i) / 2.0 / 44100.0;
			const double v = 0.18 * std::sin(2.0 * 3.14159265358979 * 440.0 * t) +
				0.12 * std::sin(2.0 * 3.14159265358979 * 660.0 * t);
			s[i] = static_cast<short>(v * 32767.0);
		}
		sb->Unlock(p1, b1, p2, b2);
		return SUCCEEDED(sb->Play(0, 0, DSBPLAY_LOOPING));
	}

	void Stop()
	{
		if (sb != nullptr)
		{
			sb->Stop();
			sb->Release();
			sb = nullptr;
		}
		if (ds != nullptr)
		{
			ds->Release();
			ds = nullptr;
		}
	}
};

static bool JobSettled(const std::string& hostJson, const char* job)
{
	const std::string key = std::string("\"job\":\"") + job + "\"";
	const size_t pos = hostJson.find(key);
	if (pos == std::string::npos)
		return false;
	const size_t winEnd = hostJson.find("}", pos);
	const std::string win = hostJson.substr(pos, winEnd == std::string::npos ? std::string::npos : winEnd - pos);
	return win.find("\"status\":\"ok\"") != std::string::npos || win.find("\"status\":\"partial\"") != std::string::npos ||
		win.find("\"status\":\"failed\"") != std::string::npos;
}

static double QpcMs(LARGE_INTEGER a, LARGE_INTEGER b)
{
	LARGE_INTEGER freq;
	QueryPerformanceFrequency(&freq);
	return static_cast<double>(b.QuadPart - a.QuadPart) * 1000.0 / static_cast<double>(freq.QuadPart);
}

int main(int argc, char** argv)
{
	const double durationSec = argc > 1 ? atof(argv[1]) : 6.0;
	const char* quality = argc > 2 ? argv[2] : "leve";
	const int fps = argc > 3 ? atoi(argv[3]) : 60;
	const char* format = argc > 4 ? argv[4] : "mp4";
	const char* encode = argc > 5 ? argv[5] : "copy";
	const UINT screenW = argc > 6 ? static_cast<UINT>(atoi(argv[6])) : 1920;
	const UINT screenH = argc > 7 ? static_cast<UINT>(atoi(argv[7])) : 1080;

	char cwd[MAX_PATH] = {};
	if (GetCurrentDirectoryA(MAX_PATH, cwd) == 0)
		return 1;
	g_baseDir = cwd;
	g_workDir = g_baseDir + "\\capture_work";
	g_addonDir = g_workDir + "\\addon";
	g_replayDir = g_workDir + "\\replays";
	g_outDir = g_workDir + "\\out";
	for (const std::string& dir : { g_workDir, g_addonDir, g_addonDir + "\\ipc", g_addonDir + "\\work",
		g_replayDir, g_outDir })
		CreateDirectoryA(dir.c_str(), nullptr);
	DeleteFileA((g_addonDir + "\\ipc\\host.json").c_str());
	DeleteFileA((g_addonDir + "\\ipc\\state.json").c_str());

	g_failStretch = GetEnvironmentVariableA("MR_CAP_FAIL_STRETCH", nullptr, 0) > 0;
	g_failBbReadback = GetEnvironmentVariableA("MR_CAP_FAIL_BB_READBACK", nullptr, 0) > 0;
	InitFakeDevice(screenW, screenH);

	HMODULE dll = LoadLibraryA((g_baseDir + "\\..\\build\\MatchRecorderCore.dll").c_str());
	if (dll == nullptr)
	{
		printf("LoadLibrary failed: %lu\n", GetLastError());
		return 1;
	}
	InitFn init = reinterpret_cast<InitFn>(GetProcAddress(dll, "UNI2_AddonInit"));
	ShutdownFn shutdown = reinterpret_cast<ShutdownFn>(GetProcAddress(dll, "UNI2_AddonShutdown"));
	if (init == nullptr || shutdown == nullptr)
		return 1;

	Uni2AddonHost host;
	std::memset(&host, 0, sizeof(host));
	host.apiVersion = UNI2_ADDON_API_VERSION;
	host.imVersion = "capture-harness";
	host.gameDir = g_baseDir.c_str();
	host.modRootDir = g_baseDir.c_str();
	host.log = &LogCb;
	host.getD3D9Device = &GetD3D9Device;
	host.registerFrameCallback = &RegisterFrameCb;
	host.registerRenderCallback = &RegisterRenderCb;
	host.registerDeviceCallbacks = &RegisterDeviceCb;
	host.createHook = &CreateHook;
	host.setHookEnabled = &SetHookEnabled;
	host.getReplayFolder = &GetReplayFolder;
	host.saveReplayRecord = &SaveReplayRecord;

	if (!init(&host, g_addonDir.c_str()))
	{
		printf("init failed\n");
		return 1;
	}
	const std::string outDir = ForJson(g_outDir);
	const std::string statePath = g_addonDir + "\\ipc\\state.json";

	WriteText(statePath, StateJson("{}", outDir, quality, fps, format, encode));
	Sleep(400);
	// Drive the frame callback once so the DLL installs the Present hook.
	if (g_frameCb != nullptr)
		reinterpret_cast<void(__stdcall*)(void*)>(g_frameCb)(nullptr);
	if (g_presentDetour == nullptr)
	{
		printf("!! Present hook nao instalado\n");
		return 1;
	}

	const char* job = "20261228-030000";
	WriteText(statePath, StateJson("{\"1\":" + EventInner(1, "prepare", job, "{\"offline\":false,\"local_side\":0}") + "}", outDir,
		quality, fps, format, encode));
	Sleep(300);
	WriteText(statePath, StateJson("{\"2\":" + EventInner(2, "started", job, "{\"offline\":false,\"match_index\":1,\"start_clock\":2.0}") + "}",
		outDir, quality, fps, format, encode));
	Sleep(400);

	Tone tone;
	const bool toneOk = tone.Start();
	printf("tone=%d device=%ux%u quality=%s fps=%d format=%s encode=%s duration=%.1fs\n", toneOk ? 1 : 0, screenW,
		screenH, quality, fps, format, encode, durationSec);

	LARGE_INTEGER startQpc, nowQpc, freq;
	QueryPerformanceFrequency(&freq);
	QueryPerformanceCounter(&startQpc);
	double maxMs = 0.0;
	double sumMs = 0.0;
	const LONGLONG totalFrames = static_cast<LONGLONG>(durationSec * fps);
	PresentFn present = reinterpret_cast<PresentFn>(g_presentDetour);
	for (LONGLONG f = 0; f < totalFrames; ++f)
	{
		const LONGLONG target = startQpc.QuadPart + (f * freq.QuadPart) / fps;
		for (;;)
		{
			QueryPerformanceCounter(&nowQpc);
			const LONGLONG remain = target - nowQpc.QuadPart;
			if (remain <= 0)
				break;
			const DWORD ms = static_cast<DWORD>(remain * 1000 / freq.QuadPart);
			Sleep(ms > 1 ? ms - 1 : 0);
		}
		LARGE_INTEGER a, b;
		QueryPerformanceCounter(&a);
		if (g_frameCb != nullptr)
			reinterpret_cast<void(__stdcall*)(void*)>(g_frameCb)(nullptr);
		present(&g_device, nullptr, nullptr, nullptr, nullptr);
		QueryPerformanceCounter(&b);
		const double ms = QpcMs(a, b);
		sumMs += ms;
		if (ms > maxMs)
			maxMs = ms;
	}
	QueryPerformanceCounter(&nowQpc);
	const double wallMs = QpcMs(startQpc, nowQpc);
	printf("present: frames=%lld wall=%.1fms avg_present=%.3fms max_present=%.3fms\n", static_cast<long long>(totalFrames),
		wallMs, totalFrames > 0 ? sumMs / static_cast<double>(totalFrames) : 0.0, maxMs);
	tone.Stop();
	Sleep(250);

	const std::string repName = "capdummy_MR-20261228-030000.rep";
	WriteText(g_replayDir + "\\" + repName, std::string(4096, 'R'));
	std::string endedPayload = "{\"job\":\"";
	endedPayload += job;
	endedPayload += "\",\"offline\":false,\"match_index\":1,\"ending\":\"decided\",\"winner\":0,\"local_side\":0,"
		"\"chara\":[0,1],\"chara_name\":[\"A\",\"B\"],\"rep_name\":\"" + repName +
		"\",\"rep_bytes\":4096,\"save_error\":\"\",\"no_capture\":false}";
	const std::string events = "{\"3\":" + EventInner(3, "ended", job, endedPayload) + ",\"4\":" +
		EventInner(4, "finish", job, "{\"reason\":\"voltou ao lobby\",\"match_index\":1}") + "}";
	WriteText(statePath, StateJson(events, outDir, quality, fps, format, encode));

	bool settled = false;
	for (int i = 0; i < 300; ++i)
	{
		Sleep(200);
		if (JobSettled(ReadText(g_addonDir + "\\ipc\\host.json"), job))
		{
			settled = true;
			break;
		}
	}
	const std::string hostJson = ReadText(g_addonDir + "\\ipc\\host.json");
	printf("---- host.json (settled=%d) ----\n%s\n-------------------------\n", settled ? 1 : 0, hostJson.c_str());
	printf("presentCalls=%ld stretch=%ld readback=%ld\n", g_presentCalls, g_stretchCalls, g_readbackCalls);

	shutdown();
	FreeLibrary(dll);
	return settled ? 0 : 2;
}
