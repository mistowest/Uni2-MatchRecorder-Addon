// Standalone smoke test for MatchRecorderCore.dll (no game needed).
// Loads the addon DLL with a fake Uni2AddonHost, drives the IPC protocol by
// writing ipc/state.json and prints ipc/host.json after each step.
#include <windows.h>

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <string>

#include "AddonApi.h"

typedef bool(__stdcall* InitFn)(const Uni2AddonHost*, const char*);
typedef void(__stdcall* ShutdownFn)();

static std::string g_baseDir;
static std::string g_workDir;
static std::string g_addonDir;
static std::string g_replayDir;
static std::string g_outDir;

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

static void PrintHost(const char* label)
{
	printf("---- host.json [%s] ----\n%s\n-------------------------\n", label,
		ReadText(g_addonDir + "\\ipc\\host.json").c_str());
}

static void __stdcall LogCb(int level, const char* msg)
{
	printf("[hostlog:%d] %s\n", level, msg != nullptr ? msg : "");
}
static void __stdcall RegisterFrameCb(void(__stdcall*)(void*), void*) {}
static void __stdcall RegisterRenderCb(void(__stdcall*)(void*), void*) {}
static void __stdcall RegisterDeviceCb(void(__stdcall*)(void*), void(__stdcall*)(void*), void*) {}
static void* __stdcall GetD3D9Device() { return nullptr; }
static bool __stdcall CreateHook(void*, void*, void**, const char*) { return false; }
static bool __stdcall SetHookEnabled(void*, bool) { return false; }
static bool __stdcall GetReplayFolder(char* out, size_t size)
{
	if (out == nullptr || size < g_replayDir.size() + 1)
		return false;
	memcpy(out, g_replayDir.c_str(), g_replayDir.size() + 1);
	return true;
}
static bool __stdcall SaveReplayRecord(const uint8_t*, size_t, const char*, const char*, const char*, char*, size_t)
{
	return false;
}

static std::string StateJson(const std::string& events, const std::string& cmd, const std::string& outputDir,
	const char* quality = "leve", int fps = 60, const char* encode = "copy", const char* format = "mp4")
{
	std::string s = "{";
	s += "\"proto\":1,\"session\":\"test-session\",\"seq\":1,\"rev\":1,\"time_ms\":1234,\"clock\":1.0,"
		 "\"epoch\":0,\"scene\":1,\"scene_frames\":10,\"in_match\":true,\"online\":true,\"spectating\":false,"
		 "\"training\":false,\"phase\":\"idle\",\"job\":\"\",\"active\":{},\"events\":";
	s += events;
	s += ",\"cmd\":";
	s += cmd;
	s += ",\"settings\":{\"enabled\":true,\"format\":\"";
	s += format;
	s += "\",\"encode\":\"";
	s += encode;
	s += "\",\"crf\":20,\"tail_sec\":0,\"output_dir\":\"";
	s += outputDir;
	s += "\",\"hud\":true,\"quality\":\"";
	s += quality;
	s += "\",\"fps\":";
	s += std::to_string(fps);
	const char* langEnv = std::getenv("MR_HARNESS_LANG");
	const char* language = (langEnv != nullptr && *langEnv != '\0') ? langEnv : "en";
	s += ",\"language\":\"";
	s += language;
	s += "\"}}";
	return s;
}

static std::string EventJson(int id, const char* type, const char* job, const std::string& payload)
{
	std::string s = "{\"";
	s += std::to_string(id);
	s += "\":{\"id\":";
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
	s += "}}";
	return s;
}

int main(int argc, char** argv)
{
	const bool doShutdown = !(argc > 1 && std::strcmp(argv[1], "--keep") == 0);
	char cwd[MAX_PATH] = {};
	if (GetCurrentDirectoryA(MAX_PATH, cwd) == 0)
	{
		printf("GetCurrentDirectory failed: %lu\n", GetLastError());
		return 1;
	}
	g_baseDir = cwd;
	g_workDir = g_baseDir + "\\harness_work";
	g_addonDir = g_workDir + "\\addon_test";
	g_replayDir = g_workDir + "\\replays";
	g_outDir = g_workDir + "\\out";
	for (const std::string& dir : { g_workDir, g_addonDir, g_addonDir + "\\ipc", g_addonDir + "\\work",
		g_replayDir, g_outDir })
	{
		CreateDirectoryA(dir.c_str(), nullptr);
	}
	DeleteFileA((g_addonDir + "\\ipc\\host.json").c_str());
	DeleteFileA((g_addonDir + "\\ipc\\state.json").c_str());

	HMODULE dll = LoadLibraryA((g_baseDir + "\\..\\build\\MatchRecorderCore.dll").c_str());
	if (dll == nullptr)
	{
		printf("LoadLibrary failed: %lu\n", GetLastError());
		return 1;
	}
	InitFn init = reinterpret_cast<InitFn>(GetProcAddress(dll, "UNI2_AddonInit"));
	ShutdownFn shutdown = reinterpret_cast<ShutdownFn>(GetProcAddress(dll, "UNI2_AddonShutdown"));
	if (init == nullptr || shutdown == nullptr)
	{
		printf("missing exports\n");
		return 1;
	}

	Uni2AddonHost host;
	std::memset(&host, 0, sizeof(host));
	host.apiVersion = UNI2_ADDON_API_VERSION;
	host.imVersion = "harness";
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

	printf("calling init...\n");
	const bool ok = init(&host, g_addonDir.c_str());
	printf("init -> %d\n", ok ? 1 : 0);
	if (!ok)
		return 1;

	const std::string outDir = ForJson(g_outDir);

	// Step 1: idle state
	WriteText(g_addonDir + "\\ipc\\state.json", StateJson("{}", "{}", outDir));
	Sleep(400);
	PrintHost("idle");

	// Step 2: test command (5 s capture)
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson("{}", "{\"seq\":1,\"name\":\"test\",\"arg\":\"\"}", outDir));
	Sleep(600);
	PrintHost("test started");
	Sleep(5600);
	WriteText(g_addonDir + "\\ipc\\state.json", StateJson("{}", "{}", outDir));
	Sleep(500);
	PrintHost("test done");

	// Step 3: continuous session (two matches/rematch -> finish)
	const char* job1 = "20261228-020000";
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(1, "prepare", job1, "{\"offline\":false,\"local_side\":0}"), "{}", outDir));
	Sleep(500);
	PrintHost("prepare");

	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(2, "started", job1, "{\"offline\":false,\"match_index\":1,\"start_clock\":2.0}"), "{}", outDir));
	Sleep(500);
	PrintHost("started match 1");

	// First match ends: replay saved, session keeps capturing.
	const std::string repName1 = "dummy_MR-20261228-020000.rep";
	WriteText(g_replayDir + "\\" + repName1, std::string(2048, 'R'));
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(3, "ended", job1,
			"{\"job\":\"" + std::string(job1) + "\",\"offline\":false,\"match_index\":1,\"ending\":\"decided\",\"winner\":0,"
			"\"local_side\":0,\"chara\":[0,1],\"chara_name\":[\"A\",\"B\"],\"rep_name\":\"" + repName1 +
			"\",\"rep_bytes\":2048,\"save_error\":\"\",\"no_capture\":false}"), "{}", outDir));
	Sleep(600);
	PrintHost("match 1 ended (session continues)");

	// Rematch: second match in the same session/capture.
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(4, "started", job1, "{\"offline\":false,\"match_index\":2,\"start_clock\":4.0}"), "{}", outDir));
	Sleep(400);
	const std::string repName2 = "dummy2_MR-20261228-020000.rep";
	WriteText(g_replayDir + "\\" + repName2, std::string(4096, 'S'));
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(5, "ended", job1,
			"{\"job\":\"" + std::string(job1) + "\",\"offline\":false,\"match_index\":2,\"ending\":\"decided\",\"winner\":1,"
			"\"local_side\":0,\"chara\":[2,3],\"chara_name\":[\"C\",\"D\"],\"rep_name\":\"" + repName2 +
			"\",\"rep_bytes\":4096,\"save_error\":\"\",\"no_capture\":false}"), "{}", outDir));
	Sleep(500);
	PrintHost("match 2 ended (session continues)");

	// Back to lobby: finish session (folder per session with video + both reps).
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(6, "finish", job1, "{\"reason\":\"voltou ao lobby\",\"match_index\":2}"), "{}", outDir));
	Sleep(500);
	PrintHost("finish sent");
	Sleep(2000);
	PrintHost("finalized session 1");

	// Step 4: offline session (VS Player/CPU): synthetic prepare/started/ended events, no reps.
	const char* job2 = "20261228-020100";
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(7, "prepare", job2, "{\"offline\":true,\"local_side\":1}"), "{}", outDir, "equilibrado", 30));
	Sleep(400);
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(8, "started", job2, "{\"offline\":true,\"match_index\":1,\"start_clock\":8.0}"), "{}", outDir, "equilibrado", 30));
	Sleep(400);
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(9, "ended", job2,
			"{\"job\":\"" + std::string(job2) + "\",\"offline\":true,\"match_index\":1,\"ending\":\"offline\",\"winner\":-1,"
			"\"rep_name\":\"\",\"rep_bytes\":0,\"save_error\":\"\"}"), "{}", outDir, "equilibrado", 30));
	Sleep(300);
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(10, "started", job2, "{\"offline\":true,\"match_index\":2,\"start_clock\":10.0}"), "{}", outDir, "equilibrado", 30));
	Sleep(300);
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(11, "ended", job2,
			"{\"job\":\"" + std::string(job2) + "\",\"offline\":true,\"match_index\":2,\"ending\":\"offline\",\"winner\":-1,"
			"\"rep_name\":\"\",\"rep_bytes\":0,\"save_error\":\"\"}"), "{}", outDir, "equilibrado", 30));
	Sleep(300);
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson(EventJson(12, "finish", job2, "{\"reason\":\"fim da serie offline\",\"match_index\":2}"), "{}", outDir, "equilibrado", 30));
	Sleep(1800);
	PrintHost("offline finalized");

	// Step 5: unknown command
	WriteText(g_addonDir + "\\ipc\\state.json",
		StateJson("{}", "{\"seq\":2,\"name\":\"bogus\",\"arg\":\"\"}", outDir));
	Sleep(400);
	PrintHost("unknown cmd");

	if (doShutdown)
	{
		printf("calling shutdown...\n");
		shutdown();
		printf("shutdown returned\n");
		FreeLibrary(dll);
		printf("freed\n");
	}
	return 0;
}
