#include "util.h"

#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <ctime>

#include <shellapi.h>
#include <shlobj.h>

namespace mr
{
const Uni2AddonHost* g_host = nullptr;
std::wstring g_addonDir;
std::wstring g_ipcDir;
std::wstring g_workDir;
bool g_isWine = false;

namespace
{
std::mutex g_logMutex;
HANDLE g_logFile = INVALID_HANDLE_VALUE;
int64_t g_qpcFreq = 0;
std::mutex g_timeMutex;

double QpcFrequency()
{
	if (g_qpcFreq == 0)
	{
		LARGE_INTEGER freq = {};
		QueryPerformanceFrequency(&freq);
		g_qpcFreq = freq.QuadPart > 0 ? freq.QuadPart : 1000000;
	}
	return static_cast<double>(g_qpcFreq);
}

std::wstring TrimWideImpl(const std::wstring& text)
{
	size_t a = 0;
	size_t b = text.size();
	while (a < b && (text[a] == L' ' || text[a] == L'\t' || text[a] == L'\r' || text[a] == L'\n'))
		++a;
	while (b > a && (text[b - 1] == L' ' || text[b - 1] == L'\t' || text[b - 1] == L'\r' || text[b - 1] == L'\n'))
		--b;
	return text.substr(a, b - a);
}

std::wstring EnvWide(const wchar_t* name)
{
	wchar_t buf[1024] = {};
	const DWORD n = GetEnvironmentVariableW(name, buf, static_cast<DWORD>(sizeof(buf) / sizeof(buf[0])));
	if (n == 0 || n >= sizeof(buf) / sizeof(buf[0]))
		return std::wstring();
	return std::wstring(buf, n);
}

void WriteLogLine(int level, const char* message)
{
	std::lock_guard<std::mutex> lock(g_logMutex);
	if (g_logFile == INVALID_HANDLE_VALUE && !g_workDir.empty())
	{
		const std::wstring logPath = JoinPath(g_workDir, L"native.log");
		g_logFile = CreateFileW(logPath.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr,
			OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
	}
	if (g_logFile != INVALID_HANDLE_VALUE)
	{
		SYSTEMTIME st = {};
		GetLocalTime(&st);
		char prefix[64];
		std::snprintf(prefix, sizeof(prefix), "[%02u:%02u:%02u.%03u] ", st.wHour, st.wMinute, st.wSecond, st.wMilliseconds);
		const char* lvl = level == UNI2_LOG_ERROR ? "ERROR " : (level == UNI2_LOG_WARN ? "WARN " : "");
		std::string line = std::string(prefix) + lvl + (message != nullptr ? message : "") + "\r\n";
		DWORD written = 0;
		WriteFile(g_logFile, line.data(), static_cast<DWORD>(line.size()), &written, nullptr);
	}
	if (g_host != nullptr && g_host->log != nullptr)
	{
		std::string line = std::string("[MatchRecorder] ") + (message != nullptr ? message : "");
		g_host->log(level, line.c_str());
	}
}

void LogFormatted(int level, const char* fmt, va_list args)
{
	char buf[2048];
	std::vsnprintf(buf, sizeof(buf), fmt, args);
	buf[sizeof(buf) - 1] = '\0';
	WriteLogLine(level, buf);
}
}

void UtilInit(const Uni2AddonHost* host, const std::string& addonDirRaw)
{
	g_host = host;
	g_addonDir = AutoToWide(addonDirRaw);
	g_addonDir = NormalizePath(g_addonDir);
	g_ipcDir = JoinPath(g_addonDir, L"ipc");
	g_workDir = JoinPath(g_addonDir, L"work");

	const HMODULE ntdll = GetModuleHandleA("ntdll.dll");
	if (ntdll != nullptr && GetProcAddress(ntdll, "wine_get_version") != nullptr)
		g_isWine = true;

	EnsureDir(g_ipcDir);
	EnsureDir(g_workDir);

	const std::wstring logPath = JoinPath(g_workDir, L"native.log");
	const uint64_t logSize = FileSize(logPath);
	if (logSize > 2u * 1024u * 1024u)
	{
		DeleteFileQuiet(JoinPath(g_workDir, L"native.old.log"));
		MoveFileReplace(logPath, JoinPath(g_workDir, L"native.old.log"));
	}
	if (g_logFile != INVALID_HANDLE_VALUE)
	{
		CloseHandle(g_logFile);
		g_logFile = INVALID_HANDLE_VALUE;
	}
}

void LogInfo(const char* fmt, ...)
{
	va_list args;
	va_start(args, fmt);
	LogFormatted(UNI2_LOG_INFO, fmt, args);
	va_end(args);
}

void LogWarn(const char* fmt, ...)
{
	va_list args;
	va_start(args, fmt);
	LogFormatted(UNI2_LOG_WARN, fmt, args);
	va_end(args);
}

void LogError(const char* fmt, ...)
{
	va_list args;
	va_start(args, fmt);
	LogFormatted(UNI2_LOG_ERROR, fmt, args);
	va_end(args);
}

bool IsValidUtf8(const std::string& text)
{
	size_t i = 0;
	const size_t n = text.size();
	while (i < n)
	{
		const unsigned char c = static_cast<unsigned char>(text[i]);
		if (c < 0x80)
		{
			++i;
			continue;
		}
		int extra = 0;
		uint32_t cp = 0;
		if ((c & 0xE0) == 0xC0)
		{
			extra = 1;
			cp = c & 0x1F;
		}
		else if ((c & 0xF0) == 0xE0)
		{
			extra = 2;
			cp = c & 0x0F;
		}
		else if ((c & 0xF8) == 0xF0)
		{
			extra = 3;
			cp = c & 0x07;
		}
		else
		{
			return false;
		}
		if (i + static_cast<size_t>(extra) >= n)
			return false;
		for (int k = 1; k <= extra; ++k)
		{
			const unsigned char cc = static_cast<unsigned char>(text[i + k]);
			if ((cc & 0xC0) != 0x80)
				return false;
			cp = (cp << 6) | (cc & 0x3F);
		}
		if ((extra == 1 && cp < 0x80) || (extra == 2 && cp < 0x800) || (extra == 3 && cp < 0x10000) ||
			cp > 0x10FFFF || (cp >= 0xD800 && cp <= 0xDFFF))
			return false;
		i += static_cast<size_t>(extra) + 1;
	}
	return true;
}

std::wstring Utf8ToWide(const std::string& utf8)
{
	if (utf8.empty())
		return std::wstring();
	const int n = MultiByteToWideChar(CP_UTF8, 0, utf8.data(), static_cast<int>(utf8.size()), nullptr, 0);
	if (n <= 0)
		return std::wstring();
	std::wstring out(static_cast<size_t>(n), L'\0');
	MultiByteToWideChar(CP_UTF8, 0, utf8.data(), static_cast<int>(utf8.size()), &out[0], n);
	return out;
}

std::string WideToUtf8(const std::wstring& wide)
{
	if (wide.empty())
		return std::string();
	const int n = WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), nullptr, 0, nullptr, nullptr);
	if (n <= 0)
		return std::string();
	std::string out(static_cast<size_t>(n), '\0');
	WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()), &out[0], n, nullptr, nullptr);
	return out;
}

std::wstring AutoToWide(const std::string& bytes)
{
	if (bytes.empty())
		return std::wstring();
	if (IsValidUtf8(bytes))
		return Utf8ToWide(bytes);
	const int n = MultiByteToWideChar(CP_ACP, 0, bytes.data(), static_cast<int>(bytes.size()), nullptr, 0);
	if (n <= 0)
		return Utf8ToWide(bytes);
	std::wstring out(static_cast<size_t>(n), L'\0');
	MultiByteToWideChar(CP_ACP, 0, bytes.data(), static_cast<int>(bytes.size()), &out[0], n);
	return out;
}

std::wstring NormalizePath(const std::wstring& path)
{
	std::wstring out = path;
	for (wchar_t& c : out)
	{
		if (c == L'/')
			c = L'\\';
	}
	return out;
}

std::wstring TrimWide(const std::wstring& text)
{
	return TrimWideImpl(text);
}

std::wstring JoinPath(const std::wstring& a, const std::wstring& b)
{
	if (a.empty())
		return b;
	if (b.empty())
		return a;
	std::wstring out = a;
	if (out.back() != L'\\' && out.back() != L'/')
		out.push_back(L'\\');
	if (b.front() == L'\\' || b.front() == L'/')
		out += b.substr(1);
	else
		out += b;
	return out;
}

std::wstring DirName(const std::wstring& path)
{
	const size_t pos = path.find_last_of(L"\\/");
	if (pos == std::wstring::npos)
		return std::wstring();
	if (pos == 2 && path.size() > 2 && path[1] == L':')
		return path.substr(0, 3);
	return path.substr(0, pos);
}

std::wstring BaseName(const std::wstring& path)
{
	const size_t pos = path.find_last_of(L"\\/");
	if (pos == std::wstring::npos)
		return path;
	return path.substr(pos + 1);
}

std::wstring StemName(const std::wstring& path)
{
	std::wstring base = BaseName(path);
	const size_t dot = base.find_last_of(L'.');
	if (dot == std::wstring::npos || dot == 0)
		return base;
	return base.substr(0, dot);
}

std::string TrimAscii(const std::string& text)
{
	size_t a = 0;
	size_t b = text.size();
	auto isSpace = [](unsigned char c) { return c == ' ' || c == '\t' || c == '\r' || c == '\n'; };
	while (a < b && isSpace(static_cast<unsigned char>(text[a])))
		++a;
	while (b > a && isSpace(static_cast<unsigned char>(text[b - 1])))
		--b;
	return text.substr(a, b - a);
}

bool FileExists(const std::wstring& path)
{
	const DWORD attrs = GetFileAttributesW(path.c_str());
	return attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0;
}

bool IsDir(const std::wstring& path)
{
	const DWORD attrs = GetFileAttributesW(path.c_str());
	return attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0;
}

uint64_t FileSize(const std::wstring& path)
{
	WIN32_FILE_ATTRIBUTE_DATA data = {};
	if (!GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &data))
		return 0;
	if ((data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0)
		return 0;
	ULARGE_INTEGER size = {};
	size.HighPart = data.nFileSizeHigh;
	size.LowPart = data.nFileSizeLow;
	return size.QuadPart;
}

double FileMtimeEpoch(const std::wstring& path)
{
	WIN32_FILE_ATTRIBUTE_DATA data = {};
	if (!GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &data))
		return 0.0;
	ULARGE_INTEGER ft = {};
	ft.HighPart = data.ftLastWriteTime.dwHighDateTime;
	ft.LowPart = data.ftLastWriteTime.dwLowDateTime;
	const uint64_t ms = ft.QuadPart / 10000ULL;
	const uint64_t epochMs = 11644473600000ULL;
	return ms > epochMs ? static_cast<double>(ms - epochMs) / 1000.0 : 0.0;
}

bool EnsureDir(const std::wstring& path)
{
	if (path.empty())
		return false;
	if (IsDir(path))
		return true;
	std::wstring current;
	for (size_t i = 0; i < path.size(); ++i)
	{
		const wchar_t c = path[i];
		current.push_back(c);
		if (c == L'\\' || c == L'/' || i + 1 == path.size())
		{
			if (current.size() <= 3 && current.size() >= 2 && current[1] == L':')
				continue;
			if (current == L"\\\\")
				continue;
			CreateDirectoryW(current.c_str(), nullptr);
		}
	}
	return IsDir(path);
}

void DeleteFileQuiet(const std::wstring& path)
{
	if (!path.empty())
		DeleteFileW(path.c_str());
}

bool MoveFileReplace(const std::wstring& src, const std::wstring& dst)
{
	return MoveFileExW(src.c_str(), dst.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) != 0;
}

std::vector<std::wstring> ListFiles(const std::wstring& dir, const wchar_t* pattern)
{
	std::vector<std::wstring> result;
	WIN32_FIND_DATAW data = {};
	const std::wstring search = JoinPath(dir, pattern);
	HANDLE h = FindFirstFileW(search.c_str(), &data);
	if (h == INVALID_HANDLE_VALUE)
		return result;
	do
	{
		if ((data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0)
			continue;
		result.push_back(data.cFileName);
	} while (FindNextFileW(h, &data) != 0);
	FindClose(h);
	return result;
}

bool ReadWholeFile(const std::wstring& path, std::vector<uint8_t>& out, size_t maxBytes)
{
	out.clear();
	HANDLE h = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
		nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
	if (h == INVALID_HANDLE_VALUE)
		return false;
	LARGE_INTEGER size = {};
	if (!GetFileSizeEx(h, &size) || size.QuadPart < 0 || static_cast<uint64_t>(size.QuadPart) > maxBytes)
	{
		CloseHandle(h);
		return false;
	}
	out.resize(static_cast<size_t>(size.QuadPart));
	size_t offset = 0;
	while (offset < out.size())
	{
		DWORD got = 0;
		const DWORD want = static_cast<DWORD>((out.size() - offset) > 0x100000u ? 0x100000u : (out.size() - offset));
		if (!ReadFile(h, out.data() + offset, want, &got, nullptr) || got == 0)
		{
			CloseHandle(h);
			out.clear();
			return false;
		}
		offset += got;
	}
	CloseHandle(h);
	return true;
}

bool ReadTextFile(const std::wstring& path, std::string& out, size_t maxBytes)
{
	std::vector<uint8_t> bytes;
	if (!ReadWholeFile(path, bytes, maxBytes))
		return false;
	out.assign(reinterpret_cast<const char*>(bytes.data()), bytes.size());
	return true;
}

bool WriteFileAtomic(const std::wstring& path, const void* data, size_t size, bool flushToDisk)
{
	const std::wstring dir = DirName(path);
	if (!dir.empty() && !EnsureDir(dir))
		return false;
	wchar_t suffix[48];
	std::swprintf(suffix, sizeof(suffix) / sizeof(suffix[0]), L".tmp%d", static_cast<int>(GetCurrentThreadId()));
	const std::wstring tmp = path + suffix;
	HANDLE h = CreateFileW(tmp.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
	if (h == INVALID_HANDLE_VALUE)
		return false;
	bool ok = true;
	const uint8_t* ptr = static_cast<const uint8_t*>(data);
	size_t remaining = size;
	while (remaining > 0)
	{
		const DWORD want = static_cast<DWORD>(remaining > 0x100000u ? 0x100000u : remaining);
		DWORD written = 0;
		if (!WriteFile(h, ptr, want, &written, nullptr) || written != want)
		{
			ok = false;
			break;
		}
		ptr += written;
		remaining -= written;
	}
	if (ok && flushToDisk)
		FlushFileBuffers(h);
	CloseHandle(h);
	if (!ok)
	{
		DeleteFileW(tmp.c_str());
		return false;
	}
	if (!MoveFileExW(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH))
	{
		// Some Wine filesystems reject MOVEFILE_WRITE_THROUGH; retry without it.
		if (!MoveFileExW(tmp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING))
		{
			DeleteFileW(tmp.c_str());
			return false;
		}
	}
	return true;
}

bool WriteTextAtomic(const std::wstring& path, const std::string& text, bool flushToDisk)
{
	return WriteFileAtomic(path, text.data(), text.size(), flushToDisk);
}

bool CopyFileAtomic(const std::wstring& src, const std::wstring& dst)
{
	const std::wstring dir = DirName(dst);
	if (!dir.empty() && !EnsureDir(dir))
		return false;
	wchar_t suffix[48];
	std::swprintf(suffix, sizeof(suffix) / sizeof(suffix[0]), L".part%d", static_cast<int>(GetCurrentThreadId()));
	const std::wstring tmp = dst + suffix;
	if (!CopyFileW(src.c_str(), tmp.c_str(), FALSE))
		return false;
	if (!MoveFileExW(tmp.c_str(), dst.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH))
	{
		if (!MoveFileExW(tmp.c_str(), dst.c_str(), MOVEFILE_REPLACE_EXISTING))
		{
			DeleteFileW(tmp.c_str());
			return false;
		}
	}
	return true;
}

namespace
{
std::wstring WineLinuxHome()
{
	std::wstring user = EnvWide(L"USER");
	if (user.empty())
		user = EnvWide(L"LOGNAME");
	if (user.empty())
		user = EnvWide(L"USERNAME");
	if (user.empty())
		user = L"user";
	return L"Z:\\home\\" + user;
}
}

std::wstring DefaultOutputDir()
{
	if (g_isWine)
		return JoinPath(JoinPath(WineLinuxHome(), L"Videos"), L"UNI2-Recordings");
	wchar_t path[MAX_PATH] = {};
	if (SUCCEEDED(SHGetFolderPathW(nullptr, CSIDL_MYVIDEO | CSIDL_FLAG_CREATE, nullptr, SHGFP_TYPE_CURRENT, path)) &&
		path[0] != L'\0')
		return JoinPath(path, L"UNI2-Recordings");
	std::wstring profile = EnvWide(L"USERPROFILE");
	if (profile.empty())
		profile = L"C:\\Users\\Default";
	return JoinPath(JoinPath(profile, L"Videos"), L"UNI2-Recordings");
}

std::wstring InternalPath(const std::string& userPath)
{
	const std::string trimmed = TrimAscii(userPath);
	if (trimmed.empty())
		return std::wstring();
	std::wstring path = AutoToWide(trimmed);
	path = NormalizePath(path);

	if (!path.empty() && path[0] == L'~' && (path.size() == 1 || path[1] == L'\\'))
	{
		std::wstring home;
		if (g_isWine)
			home = WineLinuxHome();
		else
			home = EnvWide(L"USERPROFILE");
		if (path.size() == 1)
			return home;
		return JoinPath(home, path.substr(2));
	}

	if (g_isWine && !path.empty() && path[0] == L'\\' && (path.size() == 1 || path[1] != L'\\'))
	{
		// Unix absolute path translated to Z: drive.
		return L"Z:" + path;
	}

	const bool absolute = (path.size() >= 2 && path[1] == L':') ||
		(path.size() >= 2 && path[0] == L'\\' && path[1] == L'\\');
	if (!absolute)
	{
		if (g_isWine)
			return JoinPath(WineLinuxHome(), path);
		const std::wstring profile = EnvWide(L"USERPROFILE");
		if (!profile.empty())
			return JoinPath(profile, path);
	}
	return path;
}

std::wstring ResolveOutputDir(const std::string& rawUserSetting)
{
	std::wstring path = InternalPath(rawUserSetting);
	if (path.empty())
		path = DefaultOutputDir();
	while (path.size() > 3 && (path.back() == L'\\' || path.back() == L'/'))
		path.pop_back();
	return path;
}

std::string DisplayPath(const std::wstring& internalPath)
{
	if (g_isWine && internalPath.size() >= 3 && (internalPath[0] == L'Z' || internalPath[0] == L'z') &&
		internalPath[1] == L':' && internalPath[2] == L'\\')
	{
		std::string out = "/";
		const std::string rest = WideToUtf8(internalPath.substr(3));
		for (char c : rest)
			out.push_back(c == '\\' ? '/' : c);
		return out;
	}
	return WideToUtf8(internalPath);
}

std::wstring GetReplayDir()
{
	if (g_host != nullptr && g_host->getReplayFolder != nullptr)
	{
		char buf[1024] = {};
		if (g_host->getReplayFolder(buf, sizeof(buf)) && buf[0] != '\0')
			return NormalizePath(AutoToWide(buf));
	}
	const std::wstring modRoot = DirName(DirName(g_addonDir));
	return JoinPath(modRoot, L"Replays");
}

std::string SanitizeStem(const std::string& stem)
{
	std::string out;
	out.reserve(stem.size());
	for (unsigned char c : stem)
	{
		if (c < 0x20 || c == '/' || c == '\\' || c == ':' || c == '*' || c == '?' || c == '"' || c == '<' ||
			c == '>' || c == '|')
			out.push_back('_');
		else
			out.push_back(static_cast<char>(c));
	}
	while (!out.empty() && (out.front() == ' ' || out.front() == '.'))
		out.erase(out.begin());
	while (!out.empty() && (out.back() == ' ' || out.back() == '.'))
		out.pop_back();
	if (out.size() > 160)
	{
		out.resize(160);
		while (!out.empty() && (static_cast<unsigned char>(out.back()) & 0xC0) == 0x80)
			out.pop_back();
		while (!out.empty() && (out.back() == ' ' || out.back() == '.'))
			out.pop_back();
	}
	if (out.empty())
		out = "UNI2_recording";
	return out;
}

std::string UniqueOutputBase(const std::wstring& outDir, const std::string& stem, const std::string& fmt)
{
	for (int index = 1; index < 10000; ++index)
	{
		std::string candidate = stem;
		if (index > 1)
			candidate += "_" + std::to_string(index);
		const std::wstring wcand = Utf8ToWide(candidate);
		const std::wstring video = JoinPath(outDir, wcand + L"." + Utf8ToWide(fmt));
		const std::wstring rep = JoinPath(outDir, wcand + L".rep");
		if (!FileExists(video) && !FileExists(rep))
			return candidate;
	}
	return stem + "_" + std::to_string(NowUnixMs());
}

std::string LocalTimeStamp(int64_t unixSeconds, const char* format)
{
	std::lock_guard<std::mutex> lock(g_timeMutex);
	time_t t = static_cast<time_t>(unixSeconds);
	struct tm tmv = {};
#ifdef _WIN32
	localtime_s(&tmv, &t);
#else
	tmv = *localtime(&t);
#endif
	char buf[128] = {};
	std::strftime(buf, sizeof(buf), format, &tmv);
	return std::string(buf);
}

bool ShellOpenFolder(const std::wstring& path)
{
	if (!EnsureDir(path))
		return false;
	const HINSTANCE result = ShellExecuteW(nullptr, L"open", path.c_str(), nullptr, nullptr, SW_SHOWNORMAL);
	return reinterpret_cast<INT_PTR>(result) > 32;
}

int64_t NowUnixMs()
{
	FILETIME ft = {};
	GetSystemTimeAsFileTime(&ft);
	ULARGE_INTEGER value = {};
	value.HighPart = ft.dwHighDateTime;
	value.LowPart = ft.dwLowDateTime;
	// 100ns intervals since 1601-01-01; convert to ms since 1970-01-01.
	const uint64_t ms = value.QuadPart / 10000ULL;
	const uint64_t epochMs = 11644473600000ULL;
	return static_cast<int64_t>(ms > epochMs ? ms - epochMs : 0);
}

double NowUnixDouble()
{
	return static_cast<double>(NowUnixMs()) / 1000.0;
}

int64_t QpcNow()
{
	LARGE_INTEGER now = {};
	QueryPerformanceCounter(&now);
	return now.QuadPart;
}

double QpcDeltaUs(int64_t start, int64_t end)
{
	return static_cast<double>(end - start) * 1000000.0 / QpcFrequency();
}

double NowSteadySeconds()
{
	return static_cast<double>(QpcNow()) / QpcFrequency();
}
}
