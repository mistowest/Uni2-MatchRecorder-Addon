#pragma once

#include <windows.h>
#include <cstdint>
#include <string>
#include <vector>

#include "AddonApi.h"

namespace mr
{
constexpr const char* kConfigSection = "MatchRecorder";
constexpr int kProto = 1;
constexpr const char* kNativeVersion = "1.3.0";

extern const Uni2AddonHost* g_host;
extern std::wstring g_addonDir;
extern std::wstring g_ipcDir;
extern std::wstring g_workDir;
extern bool g_isWine;

void UtilInit(const Uni2AddonHost* host, const std::string& addonDirRaw);
void LogInfo(const char* fmt, ...);
void LogWarn(const char* fmt, ...);
void LogError(const char* fmt, ...);

std::wstring Utf8ToWide(const std::string& utf8);
std::string WideToUtf8(const std::wstring& wide);
bool IsValidUtf8(const std::string& text);
std::wstring AutoToWide(const std::string& bytes);

std::wstring JoinPath(const std::wstring& a, const std::wstring& b);
std::wstring DirName(const std::wstring& path);
std::wstring BaseName(const std::wstring& path);
std::wstring StemName(const std::wstring& path);
std::wstring NormalizePath(const std::wstring& path);
std::string TrimAscii(const std::string& text);

bool FileExists(const std::wstring& path);
bool IsDir(const std::wstring& path);
uint64_t FileSize(const std::wstring& path);
double FileMtimeEpoch(const std::wstring& path);
bool EnsureDir(const std::wstring& path);
void DeleteFileQuiet(const std::wstring& path);
bool MoveFileReplace(const std::wstring& src, const std::wstring& dst);
std::vector<std::wstring> ListFiles(const std::wstring& dir, const wchar_t* pattern);

bool ReadWholeFile(const std::wstring& path, std::vector<uint8_t>& out, size_t maxBytes = 32u * 1024u * 1024u);
bool ReadTextFile(const std::wstring& path, std::string& out, size_t maxBytes = 32u * 1024u * 1024u);
bool WriteFileAtomic(const std::wstring& path, const void* data, size_t size, bool flushToDisk = false);
bool WriteTextAtomic(const std::wstring& path, const std::string& text, bool flushToDisk = false);
bool CopyFileAtomic(const std::wstring& src, const std::wstring& dst);

std::wstring DefaultOutputDir();
std::wstring InternalPath(const std::string& userPath);
std::wstring ResolveOutputDir(const std::string& rawUserSetting);
std::string DisplayPath(const std::wstring& internalPath);
std::wstring GetReplayDir();
std::string SanitizeStem(const std::string& stem);
std::string UniqueOutputBase(const std::wstring& outDir, const std::string& stem, const std::string& fmt);
std::string LocalTimeStamp(int64_t unixSeconds, const char* format);
bool ShellOpenFolder(const std::wstring& path);

int64_t NowUnixMs();
double NowUnixDouble();
double NowSteadySeconds();
int64_t QpcNow();
double QpcDeltaUs(int64_t start, int64_t end);

// Minimal Win32 UTF-8 helper for JSON where wide output is needed.
std::wstring TrimWide(const std::wstring& text);
}
