#include "audio_capture.h"
#include "controller.h"
#include "recorder.h"
#include "util.h"

#include <windows.h>
#include <d3d9.h>

#include <atomic>
#include <memory>
#include <mutex>
#include <string>

namespace
{
using PresentFn = HRESULT(STDMETHODCALLTYPE*)(IDirect3DDevice9*, const RECT*, const RECT*, HWND, const RGNDATA*);

std::unique_ptr<Controller> g_controller;
std::atomic<bool> g_presentHookInstalled{ false };
std::atomic<bool> g_hookFailLogged{ false };
void* g_presentTarget = nullptr;
void* g_presentOriginal = nullptr;
std::mutex g_hookMutex;
double g_lastHookAttemptMono = -100.0;

HRESULT STDMETHODCALLTYPE MatchRecorderPresent(IDirect3DDevice9* device, const RECT* sourceRect, const RECT* destRect,
	HWND destWindowOverride, const RGNDATA* dirtyRegion)
{
	if (device != nullptr)
	{
		void* gameDevice = (mr::g_host != nullptr && mr::g_host->getD3D9Device != nullptr) ? mr::g_host->getD3D9Device() : nullptr;
		if (gameDevice == nullptr || gameDevice == device)
			Recorder::PresentCapture(device);
	}
	PresentFn original = reinterpret_cast<PresentFn>(g_presentOriginal);
	if (original == nullptr)
		return D3D_OK;
	return original(device, sourceRect, destRect, destWindowOverride, dirtyRegion);
}

void TryInstallPresentHook()
{
	if (g_presentHookInstalled.load(std::memory_order_acquire))
		return;
	const Uni2AddonHost* host = mr::g_host;
	if (host == nullptr || host->getD3D9Device == nullptr || host->createHook == nullptr)
		return;
	std::lock_guard<std::mutex> lk(g_hookMutex);
	if (g_presentHookInstalled.load(std::memory_order_relaxed))
		return;
	const double mono = mr::NowSteadySeconds();
	if (mono - g_lastHookAttemptMono < 2.0)
		return;
	g_lastHookAttemptMono = mono;
	void* device = host->getD3D9Device();
	if (device == nullptr)
		return;
	void** vtable = *reinterpret_cast<void***>(device);
	if (vtable == nullptr)
		return;
	void* target = vtable[17];
	if (target == nullptr)
		return;
	void* original = nullptr;
	const bool ok = host->createHook(target, reinterpret_cast<void*>(&MatchRecorderPresent), &original, "MatchRecorderPresent");
	if (ok && original != nullptr)
	{
		g_presentTarget = target;
		g_presentOriginal = original;
		g_presentHookInstalled.store(true, std::memory_order_release);
		mr::LogInfo("Present hook installed (target=%p original=%p)", target, original);
	}
	else if (!g_hookFailLogged.exchange(true))
	{
		mr::LogWarn("could not install Present hook; using render callback");
	}
}

void __stdcall RenderCallbackThunk(void*)
{
	TryInstallPresentHook();
	if (!g_presentHookInstalled.load(std::memory_order_acquire))
		Recorder::RenderCallback(nullptr);
}

void __stdcall FrameCallbackThunk(void*)
{
	// Also try installing the Present hook from the regular frame callback; useful when the
	// render callback is suppressed (e.g. streamer mode).
	TryInstallPresentHook();
}

void __stdcall DeviceLostThunk(void*)
{
	Recorder::DeviceLostCallback(nullptr);
}

void __stdcall DeviceResetThunk(void*)
{
	Recorder::DeviceResetCallback(nullptr);
}
}

extern "C" __declspec(dllexport) bool __stdcall UNI2_AddonInit(const Uni2AddonHost* host, const char* addonDir)
{
	if (host == nullptr || addonDir == nullptr)
		return false;
	if (host->apiVersion < UNI2_ADDON_API_VERSION)
		return false;
	mr::UtilInit(host, std::string(addonDir));
	mr::LogInfo("MatchRecorderCore v%s init (api=%u, wine=%d)", mr::kNativeVersion, host->apiVersion,
		mr::g_isWine ? 1 : 0);
	if (host->registerFrameCallback != nullptr)
		host->registerFrameCallback(&FrameCallbackThunk, nullptr);
	if (host->registerRenderCallback != nullptr)
		host->registerRenderCallback(&RenderCallbackThunk, nullptr);
	if (host->registerDeviceCallbacks != nullptr)
		host->registerDeviceCallbacks(&DeviceLostThunk, &DeviceResetThunk, nullptr);
	g_controller = std::make_unique<Controller>();
	if (!g_controller->Start())
	{
		mr::LogError("failed to start native controller");
		g_controller.reset();
		return false;
	}
	return true;
}

extern "C" __declspec(dllexport) void __stdcall UNI2_AddonShutdown()
{
	mr::LogInfo("MatchRecorderCore shutdown");
	if (g_presentHookInstalled.load(std::memory_order_acquire) && mr::g_host != nullptr && mr::g_host->setHookEnabled != nullptr &&
		g_presentTarget != nullptr)
	{
		mr::g_host->setHookEnabled(g_presentTarget, false);
		g_presentHookInstalled.store(false, std::memory_order_release);
	}
	if (g_controller)
	{
		g_controller->Shutdown();
		g_controller.reset();
	}
	AudioCapture::Instance().Shutdown();
}

BOOL APIENTRY DllMain(HMODULE module, DWORD reason, LPVOID reserved)
{
	(void)reserved;
	if (reason == DLL_PROCESS_ATTACH)
		DisableThreadLibraryCalls(module);
	return TRUE;
}
