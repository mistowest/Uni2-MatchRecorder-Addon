#include "controller.h"

#include "audio_capture.h"
#include "i18n.h"
#include "json.h"
#include "recorder.h"
#include "util.h"

#include <windows.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <ctime>
#include <deque>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <utility>
#include <vector>

using namespace mr;

namespace
{
constexpr int kLoopSleepMs = 50;
constexpr double kHostJsonInterval = 1.0;
constexpr double kStaleTimeoutSeconds = 20.0;
constexpr double kMaxCaptureSeconds = 1800.0;
constexpr int kTestSeconds = 5;
constexpr double kEventMaxAgeSeconds = 8.0;
constexpr double kShutdownGraceSeconds = 5.0;
constexpr size_t kMaxHistoryEntries = 40;
constexpr size_t kMaxJobsInHostJson = 12;
constexpr size_t kMaxInternalText = 300;

std::string FormatText(const char* fmt, ...)
{
	char buf[2048];
	va_list args;
	va_start(args, fmt);
	std::vsnprintf(buf, sizeof(buf), fmt, args);
	va_end(args);
	buf[sizeof(buf) - 1] = '\0';
	return std::string(buf);
}

std::string TruncateText(const std::string& text, size_t maxLen)
{
	if (text.size() <= maxLen)
		return text;
	return text.substr(0, maxLen);
}

std::string JoinStrings(const std::vector<std::string>& parts, const char* sep)
{
	std::string out;
	for (size_t i = 0; i < parts.size(); ++i)
	{
		if (i > 0)
			out += sep;
		out += parts[i];
	}
	return out;
}

bool Contains(const std::string& haystack, const std::string& needle)
{
	return haystack.find(needle) != std::string::npos;
}

std::wstring EntryInternalPath(const std::string& displayPath)
{
	return InternalPath(displayPath);
}

struct Settings
{
	bool enabled = true;
	std::string format = "mp4";
	std::string encode = "copy";
	int crf = 20;
	int tailSec = 0;
	std::string outputDir;
	bool hud = true;
	std::string quality = "leve";
	int fps = 60;
	std::string language = "en";
};

bool operator==(const Settings& a, const Settings& b)
{
	return a.enabled == b.enabled && a.format == b.format && a.encode == b.encode && a.crf == b.crf &&
		a.tailSec == b.tailSec && a.outputDir == b.outputDir && a.hud == b.hud && a.quality == b.quality &&
		a.fps == b.fps && a.language == b.language;
}

bool operator!=(const Settings& a, const Settings& b)
{
	return !(a == b);
}

Settings ParseSettings(const Json& raw, const Settings& fallback)
{
	Settings s = fallback;
	if (!raw.IsObject())
		return s;
	s.enabled = raw.GetBool("enabled", fallback.enabled);
	const std::string fmt = raw.GetString("format", fallback.format);
	s.format = (fmt == "mkv") ? "mkv" : "mp4";
	const std::string enc = raw.GetString("encode", fallback.encode);
	s.encode = (enc == "encode") ? "encode" : "copy";
	int crf = raw.GetInt("crf", fallback.crf);
	if (crf < 14)
		crf = 14;
	if (crf > 32)
		crf = 32;
	s.crf = crf;
	int tail = raw.GetInt("tail_sec", fallback.tailSec);
	if (tail < 0)
		tail = 0;
	if (tail > 30)
		tail = 30;
	s.tailSec = tail;
	s.outputDir = raw.GetString("output_dir", fallback.outputDir);
	s.hud = raw.GetBool("hud", fallback.hud);
	const std::string q = raw.GetString("quality", fallback.quality);
	if (q == "leve" || q == "equilibrado" || q == "alto")
		s.quality = q;
	else
		s.quality = "leve";
	const int fps = raw.GetInt("fps", fallback.fps);
	s.fps = (fps == 30) ? 30 : 60;
	s.language = NormalizeLanguage(raw.GetString("language", fallback.language));
	return s;
}

Json SettingsToJson(const Settings& s)
{
	Json j = Json::MakeObject();
	j.Set("enabled", s.enabled);
	j.Set("format", s.format);
	j.Set("encode", s.encode);
	j.Set("crf", s.crf);
	j.Set("tail_sec", s.tailSec);
	j.Set("output_dir", s.outputDir);
	j.Set("hud", s.hud);
	j.Set("quality", s.quality);
	j.Set("fps", s.fps);
	j.Set("language", s.language);
	return j;
}

struct JobEntry
{
	std::string job;
	std::string kind = "match";
	std::string status;
	std::string title;
	std::string video;
	std::string rep;
	double duration = 0.0;
	int64_t size = 0;
	std::string format = "mp4";
	std::string encode = "copy";
	int crf = 20;
	double createdEpoch = 0.0;
	double finishedEpoch = 0.0;
	std::string ending;
	int winner = -1;
	Json charaName = Json::MakeArray();
	std::string error;
	std::string note;
	std::string repName;
	int64_t repBytes = 0;
	bool offline = false;
	int matches = 0;
	int repCount = 0;
	Json reps = Json::MakeArray();
	std::string folder;
	std::string profile = "leve";
	int outWidth = 0;
	int outHeight = 0;
	std::string uid;
};

Json EntryToJson(const JobEntry& e)
{
	Json j = Json::MakeObject();
	j.Set("job", e.job);
	j.Set("kind", e.kind);
	j.Set("status", e.status);
	j.Set("title", e.title);
	j.Set("video", e.video);
	j.Set("rep", e.rep);
	j.Set("duration", e.duration);
	j.Set("size", e.size);
	j.Set("format", e.format);
	j.Set("encode", e.encode);
	j.Set("crf", e.crf);
	j.Set("created_epoch", e.createdEpoch);
	j.Set("finished_epoch", e.finishedEpoch);
	j.Set("ending", e.ending);
	j.Set("winner", e.winner);
	j.Set("chara_name", e.charaName);
	j.Set("error", e.error);
	j.Set("note", e.note);
	j.Set("rep_name", e.repName);
	j.Set("rep_bytes", e.repBytes);
	j.Set("offline", e.offline);
	j.Set("matches", e.matches);
	j.Set("rep_count", e.repCount);
	j.Set("reps", e.reps);
	j.Set("folder", e.folder);
	j.Set("profile", e.profile);
	j.Set("out_width", e.outWidth);
	j.Set("out_height", e.outHeight);
	return j;
}

bool EntryFromJson(const Json& j, JobEntry& e)
{
	if (!j.IsObject())
		return false;
	e = JobEntry();
	e.job = j.GetString("job", "");
	if (e.job.empty())
		return false;
	e.kind = j.GetString("kind", "match");
	if (e.kind.empty())
		e.kind = "match";
	e.status = j.GetString("status", "");
	e.title = j.GetString("title", "");
	e.video = j.GetString("video", "");
	e.rep = j.GetString("rep", "");
	e.duration = j.GetNumber("duration", 0.0);
	e.size = static_cast<int64_t>(j.GetNumber("size", 0.0));
	e.format = j.GetString("format", "mp4");
	e.encode = j.GetString("encode", "copy");
	e.crf = j.GetInt("crf", 20);
	e.createdEpoch = j.GetNumber("created_epoch", 0.0);
	e.finishedEpoch = j.GetNumber("finished_epoch", e.createdEpoch);
	e.ending = j.GetString("ending", "");
	e.winner = j.GetInt("winner", -1);
	if (const Json* cn = j.Get("chara_name"); cn != nullptr && cn->IsArray())
		e.charaName = *cn;
	else
		e.charaName = Json::MakeArray();
	e.error = j.GetString("error", "");
	e.note = j.GetString("note", "");
	e.repName = j.GetString("rep_name", "");
	e.repBytes = static_cast<int64_t>(j.GetNumber("rep_bytes", 0.0));
	e.offline = j.GetBool("offline", false);
	e.matches = j.GetInt("matches", 0);
	e.repCount = j.GetInt("rep_count", 0);
	if (const Json* reps = j.Get("reps"); reps != nullptr && reps->IsArray())
		e.reps = *reps;
	else
		e.reps = Json::MakeArray();
	e.folder = j.GetString("folder", "");
	e.profile = j.GetString("profile", "leve");
	e.outWidth = j.GetInt("out_width", 0);
	e.outHeight = j.GetInt("out_height", 0);
	e.uid = j.GetString("_uid", "");
	if (e.uid.empty())
		e.uid = FormatText("%s:%.3f", e.job.c_str(), e.createdEpoch);
	return true;
}

std::string SanitizeJobKey(const std::string& jobId)
{
	std::string key;
	key.reserve(jobId.size());
	for (unsigned char c : jobId)
	{
		const bool allowed = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' ||
			c == '.' || c == '-';
		key.push_back(allowed ? static_cast<char>(c) : '_');
	}
	if (key.empty())
		key = "job";
	return key;
}

std::wstring UniqueDirPath(const std::wstring& parent, const std::string& stem)
{
	const std::string clean = SanitizeStem(stem);
	for (int i = 1; i <= 999; ++i)
	{
		const std::string name = i == 1 ? clean : (clean + "_" + std::to_string(i));
		const std::wstring path = JoinPath(parent, Utf8ToWide(name));
		if (!IsDir(path) && !FileExists(path))
			return path;
	}
	const std::string fallback = clean + "_" + LocalTimeStamp(static_cast<int64_t>(time(nullptr)), "%Y%m%d-%H%M%S");
	return JoinPath(parent, Utf8ToWide(fallback));
}

std::wstring UniqueFilePath(const std::wstring& dir, const std::wstring& fileName)
{
	std::wstring candidate = JoinPath(dir, fileName);
	if (!FileExists(candidate))
		return candidate;
	const std::wstring stem = StemName(fileName);
	const std::wstring ext = fileName.substr(stem.size());
	for (int i = 2; i <= 999; ++i)
	{
		candidate = JoinPath(dir, stem + L"_" + Utf8ToWide(std::to_string(i)) + ext);
		if (!FileExists(candidate))
			return candidate;
	}
	return JoinPath(dir, stem + L"_" + Utf8ToWide(LocalTimeStamp(static_cast<int64_t>(time(nullptr)), "%H%M%S")) + ext);
}

// Extracts the MR job id from "<name>_MR-YYYYMMDD-HHMMSS[-N].rep", or returns empty.
std::string ExtractMrJobId(const std::string& fileName)
{
	if (fileName.size() < 4 || fileName.compare(fileName.size() - 4, 4, ".rep") != 0)
		return std::string();
	const size_t pos = fileName.rfind("_MR-");
	if (pos == std::string::npos)
		return std::string();
	const size_t start = pos + 4; // at "YYYY..."
	const size_t end = fileName.size() - 4;
	if (end - start < 15)
		return std::string();
	for (size_t i = 0; i < 15; ++i)
	{
		const char c = fileName[start + i];
		if (i == 8)
		{
			if (c != '-')
				return std::string();
		}
		else if (c < '0' || c > '9')
		{
			return std::string();
		}
	}
	size_t p = start + 15;
	if (p < end)
	{
		if (fileName[p] != '-')
			return std::string();
		++p;
		if (p >= end)
			return std::string();
		for (; p < end; ++p)
		{
			if (fileName[p] < '0' || fileName[p] > '9')
				return std::string();
		}
	}
	return fileName.substr(start, end - start);
}

struct ReplayAttachment
{
	std::string repName;
	Json report = Json::MakeObject();
	int matchIndex = 0;
	bool offline = false;
	double savedEpoch = 0.0;
};

struct CaptureState
{
	std::string job;
	std::string kind;
	std::string entryUid;
	Settings settings;
	std::wstring rawPath;
	std::wstring metaPath;
	std::unique_ptr<Recorder> recorder;

	double startedEpoch = 0.0;
	double startedEventEpoch = 0.0;
	bool hasStartedEvent = false;
	double endedEpoch = 0.0;
	bool hasEnded = false;
	double stopAt = 0.0;
	bool hasStopAt = false;
	bool offline = false;
	int matchesStarted = 0;
	int matchesEnded = 0;
	std::vector<ReplayAttachment> replays;

	Json report = Json::MakeObject();
	std::string repName;
	std::string note;
	std::string reason;
	std::string audioNote;
};

struct FinalizeTask
{
	std::shared_ptr<CaptureState> cap;
	std::string reason;
	double stopEpoch = 0.0;
};

} // namespace

struct Controller::Impl
{
	std::recursive_mutex stateMutex_;
	std::mutex queueMutex_;
	std::condition_variable queueCv_;
	std::deque<FinalizeTask> tasks_;
	bool workerStop_ = false;
	bool workerDone_ = false;

	std::thread loopThread_;
	std::thread workerThread_;
	std::atomic<bool> stopLoop_{false};
	std::atomic<bool> started_{false};
	std::atomic<bool> dirty_{false};
	std::atomic<bool> cancelRequested_{false};

	Settings settings_;
	std::wstring outputDir_;
	std::vector<std::shared_ptr<JobEntry>> jobs_;
	std::map<std::string, std::shared_ptr<JobEntry>> byUid_;
	std::map<std::string, Json> pendingReplays_;
	std::shared_ptr<CaptureState> capture_;
	int uidCounter_ = 0;

	std::string session_;
	int64_t ackEvent_ = 0;
	int64_t cmdSeq_ = 0;
	Json cmdResult_;
	double lastStateEpoch_ = 0.0;
	double lastHostWriteMono_ = -1000.0;
	double lastHostFailLog_ = -1000.0;
	double startedMono_ = 0.0;
	std::string lastError_;
	bool unpairedScanned_ = false;
	uint64_t lastStateSize_ = 0;
	int64_t lastStateMtime_ = 0;
	bool haveStateStamp_ = false;

	// -------- helpers --------

	std::shared_ptr<JobEntry> MakeEntry(const std::string& jobId, const std::string& kind, const Settings& settings)
	{
		auto entry = std::make_shared<JobEntry>();
		const double now = NowUnixDouble();
		entry->job = jobId;
		entry->kind = kind;
		entry->status = "recording";
		entry->title = jobId;
		entry->format = settings.format;
		entry->encode = settings.encode;
		entry->crf = settings.crf;
		entry->profile = settings.quality;
		entry->reps = Json::MakeArray();
		entry->createdEpoch = now;
		entry->finishedEpoch = 0.0;
		entry->winner = -1;
		entry->charaName = Json::MakeArray();
		entry->uid = FormatText("%s:%.3f", jobId.c_str(), now);
		while (byUid_.count(entry->uid) != 0)
		{
			++uidCounter_;
			entry->uid = FormatText("%s:%.3f#%d", jobId.c_str(), now, uidCounter_);
		}
		return entry;
	}

	void RegisterEntryLocked(const std::shared_ptr<JobEntry>& entry)
	{
		jobs_.push_back(entry);
		byUid_[entry->uid] = entry;
	}

	void SaveHistoryLocked()
	{
		std::vector<std::shared_ptr<JobEntry>> completed;
		for (const auto& e : jobs_)
		{
			if (e->kind == "test")
				continue;
			if (e->status == "ok" || e->status == "partial" || e->status == "failed" || e->status == "replay_only")
				completed.push_back(e);
		}
		std::stable_sort(completed.begin(), completed.end(),
			[](const std::shared_ptr<JobEntry>& a, const std::shared_ptr<JobEntry>& b)
			{ return a->createdEpoch > b->createdEpoch; });
		if (completed.size() > kMaxHistoryEntries)
			completed.resize(kMaxHistoryEntries);
		Json arr = Json::MakeArray();
		for (const auto& e : completed)
			arr.arrayValue.push_back(EntryToJson(*e));
		WriteTextAtomic(JoinPath(g_workDir, L"history.json"), arr.Dump());
	}

	void LoadHistory()
	{
		std::string text;
		if (!ReadTextFile(JoinPath(g_workDir, L"history.json"), text, 8u * 1024u * 1024u))
			return;
		std::string parseError;
		Json data = Json::Parse(text, &parseError);
		if (!data.IsArray())
			return;
		std::lock_guard<std::recursive_mutex> lk(stateMutex_);
		int loaded = 0;
		for (const Json& item : data.arrayValue)
		{
			JobEntry e;
			if (!EntryFromJson(item, e))
				continue;
			if (e.status != "ok" && e.status != "partial" && e.status != "failed" && e.status != "replay_only")
				continue;
			auto entry = std::make_shared<JobEntry>(e);
			while (byUid_.count(entry->uid) != 0)
			{
				++uidCounter_;
				entry->uid = FormatText("%s#%d", e.uid.c_str(), uidCounter_);
			}
			jobs_.push_back(entry);
			byUid_[entry->uid] = entry;
			++loaded;
		}
		LogInfo("history loaded: %d recording(s)", loaded);
	}

	void CleanupStaleParts()
	{
		const std::wstring outDir = ResolveOutputDir(std::string());
		if (!IsDir(outDir))
			return;
		auto cleanDir = [](const std::wstring& dir)
		{
			const std::vector<std::wstring> files = ListFiles(dir, L".*.part.*");
			for (const std::wstring& name : files)
				DeleteFileQuiet(JoinPath(dir, name));
		};
		cleanDir(outDir);
		WIN32_FIND_DATAW fd = {};
		HANDLE h = FindFirstFileW(JoinPath(outDir, L"*").c_str(), &fd);
		if (h == INVALID_HANDLE_VALUE)
			return;
		do
		{
			if ((fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) == 0)
				continue;
			if (wcscmp(fd.cFileName, L".") == 0 || wcscmp(fd.cFileName, L"..") == 0)
				continue;
			cleanDir(JoinPath(outDir, fd.cFileName));
		} while (FindNextFileW(h, &fd) != 0);
		FindClose(h);
	}

	Json BuildMeta(const CaptureState& cap, bool withStop, double stopEpoch) const
	{
		Json meta = Json::MakeObject();
		meta.Set("version", kNativeVersion);
		meta.Set("job", cap.job);
		meta.Set("kind", cap.kind);
		meta.Set("uid", cap.entryUid);
		meta.Set("raw", DisplayPath(cap.rawPath));
		meta.Set("log", DisplayPath(JoinPath(g_workDir, L"native.log")));
		meta.Set("settings", SettingsToJson(cap.settings));
		meta.Set("started_epoch", cap.startedEpoch);
		meta.Set("capture_pid", static_cast<int>(GetCurrentProcessId()));
		if (cap.endedEpoch > 0.0)
			meta.Set("ended_epoch", cap.endedEpoch);
		else
			meta.Set("ended_epoch", Json());
		meta.Set("tail_sec", cap.settings.tailSec);
		meta.Set("rep_name", cap.repName);
		meta.Set("report", cap.report);
		meta.Set("note", cap.note);
		meta.Set("reason", cap.reason);
		if (withStop)
			meta.Set("stop_epoch", stopEpoch);
		else
			meta.Set("stop_epoch", Json());
		meta.Set("audio_note", cap.audioNote);
		meta.Set("offline", cap.offline);
		meta.Set("matches_started", cap.matchesStarted);
		meta.Set("matches_ended", cap.matchesEnded);
		Json reps = Json::MakeArray();
		for (const ReplayAttachment& att : cap.replays)
		{
			Json r = Json::MakeObject();
			r.Set("rep_name", att.repName);
			r.Set("match_index", att.matchIndex);
			r.Set("offline", att.offline);
			r.Set("saved_epoch", att.savedEpoch);
			r.Set("report", att.report);
			reps.arrayValue.push_back(r);
		}
		meta.Set("replays", reps);
		return meta;
	}

	void WriteCaptureMeta(const CaptureState& cap, bool withStop, double stopEpoch)
	{
		const Json meta = BuildMeta(cap, withStop, stopEpoch);
		if (!WriteTextAtomic(cap.metaPath, meta.Dump()))
			LogWarn("failed to write meta job=%s", cap.job.c_str());
	}

	// -------- settings / state --------

	void ApplySettings(const Json& raw)
	{
		if (!raw.IsObject())
			return;
		std::lock_guard<std::recursive_mutex> lk(stateMutex_);
		Settings next = ParseSettings(raw, settings_);
		if (next == settings_)
			return;
		settings_ = next;
		SetLanguage(settings_.language);
		const std::wstring resolved = ResolveOutputDir(settings_.outputDir);
		if (resolved != outputDir_)
		{
			outputDir_ = resolved;
			LogInfo("output folder -> %s", DisplayPath(outputDir_).c_str());
		}
		dirty_.store(true);
	}

	std::shared_ptr<CaptureState> StartCapture(const std::string& jobId, const std::string& kind,
		const Settings& settings, const std::string& entryUid, double now, std::string& outError)
	{
		outError.clear();
		EnsureDir(g_workDir);
		const std::string key = SanitizeJobKey(jobId);
		const int seqPart = static_cast<int>(static_cast<int64_t>(now * 1000.0) % 1000000);
		if (seqPart < 0)
			return nullptr;
		const std::string base = FormatText("%s_%06d", key.c_str(), seqPart);
		const std::wstring rawPath = JoinPath(g_workDir, Utf8ToWide(base + "_raw.mkv"));
		const std::wstring metaPath = rawPath + L".json";

		CaptureConfig config;
		config.jobId = jobId;
		config.kind = kind;
		config.format = settings.format;
		config.encode = settings.encode;
		config.crf = settings.crf;
		config.fps = settings.fps;
		config.quality = settings.quality;
		config.audioBitrate = 192000;
		config.rawPath = rawPath;

		auto recorder = std::make_unique<Recorder>(config);
		std::string startError;
		if (!recorder->Start(startError))
		{
			outError = startError.empty() ? Tr("start.failed_capture") : startError;
			DeleteFileQuiet(rawPath);
			return nullptr;
		}

		auto cap = std::make_shared<CaptureState>();
		cap->job = jobId;
		cap->kind = kind;
		cap->entryUid = entryUid;
		cap->settings = settings;
		cap->rawPath = rawPath;
		cap->metaPath = metaPath;
		cap->recorder = std::move(recorder);
		cap->startedEpoch = now;
		WriteCaptureMeta(*cap, false, 0.0);
		return cap;
	}

	void StartMatchCapture(const std::string& jobId, bool offline, double now)
	{
		Settings settings;
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			settings = settings_;
		}
		std::shared_ptr<JobEntry> entry;
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			entry = MakeEntry(jobId, "match", settings);
			entry->offline = offline;
			entry->matches = 0;
			RegisterEntryLocked(entry);
		}
		std::string err;
		auto cap = StartCapture(jobId, "match", settings, entry->uid, now, err);
		if (!cap)
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			entry->status = "failed";
			entry->title = jobId;
			entry->error = err;
			entry->finishedEpoch = NowUnixDouble();
			lastError_ = TruncateText(Trf("start.failed_capture_msg", err.c_str()), kMaxInternalText);
			SaveHistoryLocked();
			dirty_.store(true);
			LogError("failed to start capture job=%s: %s", jobId.c_str(), err.c_str());
			return;
		}
		cap->offline = offline;
		WriteCaptureMeta(*cap, false, 0.0);
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			capture_ = cap;
		}
		dirty_.store(true);
		LogInfo("capture started job=%s kind=match offline=%d profile=%s %dfps raw=%s", jobId.c_str(), offline ? 1 : 0,
			settings.quality.c_str(), settings.fps, DisplayPath(cap->rawPath).c_str());
	}

	void StopAndFinalizeActive(const std::string& reason, double finishEpoch, bool discard)
	{
		std::shared_ptr<CaptureState> cap;
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			cap = capture_;
			capture_.reset();
		}
		if (!cap)
			return;

		CaptureResult res;
		if (cap->recorder)
		{
			res = cap->recorder->Stop();
			cap->recorder.reset();
		}
		const double stopEpoch = finishEpoch > 0.0 ? finishEpoch : NowUnixDouble();
		cap->reason = reason;

		if (discard)
		{
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				byUid_.erase(cap->entryUid);
				jobs_.erase(std::remove_if(jobs_.begin(), jobs_.end(),
					[&](const std::shared_ptr<JobEntry>& e) { return e->uid == cap->entryUid; }),
					jobs_.end());
			}
			DeleteFileQuiet(cap->rawPath);
			DeleteFileQuiet(cap->metaPath);
			LogInfo("capture discarded job=%s reason=%s", cap->job.c_str(), reason.c_str());
			dirty_.store(true);
			return;
		}

		if (!res.audioOk && !res.audioError.empty())
			cap->audioNote = Trf("note.no_audio", TruncateText(res.audioError, 140).c_str());
		else if (res.audioOk && !res.audioOnlyGame)
			cap->audioNote = Tr("note.audio_default_device");
		else if (!res.audioOk && !res.audioOnlyGame)
			cap->audioNote = Tr("note.audio_desktop");

		if (cap->endedEpoch <= 0.0)
		{
			cap->endedEpoch = stopEpoch;
			cap->hasEnded = true;
		}
		WriteCaptureMeta(*cap, true, stopEpoch);
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			auto it = byUid_.find(cap->entryUid);
			if (it != byUid_.end())
			{
				it->second->status = "finalizing";
				if (!cap->note.empty())
					it->second->note = cap->note;
			}
		}
		FinalizeTask task;
		task.cap = cap;
		task.reason = reason;
		task.stopEpoch = stopEpoch;
		{
			std::lock_guard<std::mutex> qlk(queueMutex_);
			tasks_.push_back(std::move(task));
		}
		queueCv_.notify_one();
		LogInfo("capture stopped job=%s reason=%s raw=%lluB", cap->job.c_str(), reason.c_str(),
			static_cast<unsigned long long>(res.rawSize));
		dirty_.store(true);
	}

	// -------- events --------

	void HandleReplayOnly(const std::string& jobId, const Json& payload, double now)
	{
		std::lock_guard<std::recursive_mutex> lk(stateMutex_);
		Settings settings = settings_;
		const bool offline = payload.GetBool("offline", false);
		const std::string repName = payload.GetString("rep_name", "");
		const std::string saveErr = payload.GetString("save_error", "");
		if (offline && repName.empty())
			return;

		std::shared_ptr<JobEntry> entry;
		for (const auto& e : jobs_)
		{
			if (e->job == jobId && e->kind == "match")
			{
				entry = e;
				break;
			}
		}
		if (entry)
		{
			const std::string st = entry->status;
			if (st == "recording" || st == "ending" || st == "finalizing" || st == "encoding")
			{
				pendingReplays_[jobId] = payload;
				dirty_.store(true);
				LogInfo("replay-only deferred job=%s (active status=%s)", jobId.c_str(), st.c_str());
				return;
			}
			bool dup = !repName.empty() && entry->repName == repName;
			if (!dup)
			{
				for (const Json& r : entry->reps.arrayValue)
				{
					if (r.GetString("rep_name", "") == repName && !repName.empty())
					{
						dup = true;
						break;
					}
				}
			}
			if (dup)
				return;
		}

		const std::wstring vf = entry && !entry->video.empty() ? EntryInternalPath(entry->video) : std::wstring();
		const bool hasVideo = !vf.empty();
		std::wstring outDir;
		std::string folderBase;
		if (hasVideo)
		{
			outDir = DirName(vf);
			folderBase = WideToUtf8(BaseName(outDir));
		}
		else
		{
			const std::wstring baseOut = ResolveOutputDir(settings.outputDir);
			EnsureDir(baseOut);
			folderBase = repName.empty() ? SanitizeStem(jobId)
				: SanitizeStem(WideToUtf8(StemName(Utf8ToWide(repName))));
			outDir = UniqueDirPath(baseOut, folderBase);
			EnsureDir(outDir);
		}

		if (!entry)
		{
			entry = MakeEntry(jobId, "match", settings);
			entry->offline = offline;
			entry->title = folderBase;
			entry->folder = DisplayPath(outDir);
			entry->status = "replay_only";
			entry->reps = Json::MakeArray();
			RegisterEntryLocked(entry);
		}
		entry->finishedEpoch = now;
		const std::string pEnding = payload.GetString("ending", "");
		if (!pEnding.empty())
			entry->ending = pEnding;
		if (const Json* w = payload.Get("winner"); w != nullptr && w->IsNumber())
			entry->winner = static_cast<int>(w->numberValue);
		if (const Json* cn = payload.Get("chara_name"); cn != nullptr && cn->IsArray() && !cn->arrayValue.empty())
			entry->charaName = *cn;
		if (const Json* rb = payload.Get("rep_bytes"); rb != nullptr && rb->IsNumber())
			entry->repBytes = static_cast<int64_t>(rb->numberValue);

		if (!repName.empty())
		{
			const std::wstring wrep = BaseName(Utf8ToWide(repName));
			const std::wstring src = JoinPath(GetReplayDir(), wrep);
			if (FileExists(src) && FileSize(src) > 0)
			{
				const std::wstring dest = UniqueFilePath(outDir, wrep);
				if (CopyFileAtomic(src, dest))
				{
					const std::string repDisplay = DisplayPath(dest);
					Json item = Json::MakeObject();
					item.Set("name", WideToUtf8(wrep));
					item.Set("path", repDisplay);
					item.Set("rep_name", repName);
					item.Set("match_index", payload.GetInt("match_index", static_cast<int>(entry->reps.arrayValue.size()) + 1));
					item.Set("ending", pEnding);
					item.Set("winner", entry->winner);
					item.Set("chara_name", entry->charaName);
					item.Set("rep_bytes", entry->repBytes);
					item.Set("offline", offline);
					entry->reps.arrayValue.push_back(item);
					entry->repCount = static_cast<int>(entry->reps.arrayValue.size());
					if (entry->rep.empty())
						entry->rep = repDisplay;
					if (entry->repName.empty())
						entry->repName = repName;
					entry->folder = DisplayPath(outDir);
					if (entry->title.empty() || entry->title == jobId)
						entry->title = folderBase;
					entry->error.clear();
					if (hasVideo)
					{
						entry->status = "ok";
						std::string note = entry->note;
						const std::string attached = Tr("note.replay_attached_later");
						if (!Contains(note, attached))
							entry->note = note.empty() ? attached : note + "; " + attached;
					}
					else
					{
						entry->status = "replay_only";
						entry->note = Tr("note.replay_only_saved");
					}
				}
				else
				{
					entry->status = hasVideo ? "partial" : "failed";
					const std::string err = Trf("err.copy_replay_code", static_cast<unsigned long>(GetLastError()));
					if (hasVideo)
						entry->note = entry->note.empty() ? err : entry->note + "; " + err;
					else
						entry->error = err;
				}
			}
			else
			{
				if (hasVideo)
				{
					if (entry->status != "ok")
						entry->status = "partial";
					const std::string msg = saveErr.empty() ? Tr("err.replay_not_found")
						: Trf("err.replay_not_found_detail", saveErr.c_str());
					if (!Contains(entry->note, msg))
						entry->note = entry->note.empty() ? msg : entry->note + "; " + msg;
				}
				else
				{
					entry->status = "failed";
					entry->error = Tr("err.replay_not_found");
				}
			}
		}
		else
		{
			if (hasVideo)
			{
				if (entry->status != "ok")
					entry->status = "partial";
				const std::string msg = saveErr.empty() ? Tr("err.replay_not_saved") : Trf("err.replay_not_saved_detail", saveErr.c_str());
				if (!Contains(entry->note, msg))
					entry->note = entry->note.empty() ? msg : entry->note + "; " + msg;
			}
			else
			{
				entry->status = "failed";
				entry->error = saveErr.empty() ? Tr("err.replay_not_saved") : saveErr;
			}
		}
		SaveHistoryLocked();
		if (entry->status == "failed")
			lastError_ = TruncateText("Replay " + jobId + ": " + entry->error, kMaxInternalText);
		dirty_.store(true);
		LogInfo("replay-only job=%s status=%s rep=%s error=%s", jobId.c_str(), entry->status.c_str(),
			entry->rep.empty() ? "-" : entry->rep.c_str(), entry->error.empty() ? "-" : entry->error.c_str());
	}

	void HandleEnded(const std::string& jobId, const Json& payload, double now, bool stale)
	{
		(void)stale;
		std::shared_ptr<CaptureState> cap;
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			cap = capture_;
		}
		if (cap && cap->job == jobId)
		{
			const bool offline = payload.GetBool("offline", false);
			const std::string repName = payload.GetString("rep_name", "");
			const int matchIndex = payload.GetInt("match_index", cap->matchesEnded + 1);
			bool duplicate = false;
			if (!repName.empty())
			{
				for (const ReplayAttachment& att : cap->replays)
				{
					if (att.repName == repName)
					{
						duplicate = true;
						break;
					}
				}
			}
			cap->hasEnded = true;
			cap->endedEpoch = now;
			cap->report = payload;
			cap->matchesEnded = std::max(cap->matchesEnded, matchIndex);
			if (!repName.empty() && !duplicate)
			{
				ReplayAttachment att;
				att.repName = repName;
				att.report = payload;
				att.matchIndex = matchIndex;
				att.offline = offline;
				att.savedEpoch = now;
				cap->replays.push_back(att);
				if (cap->repName.empty())
					cap->repName = repName;
			}
			WriteCaptureMeta(*cap, false, 0.0);
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				auto it = byUid_.find(cap->entryUid);
				if (it != byUid_.end())
				{
					it->second->matches = std::max(cap->matchesStarted, cap->matchesEnded);
					const std::string ending = payload.GetString("ending", "");
					if (!ending.empty())
						it->second->ending = ending;
					if (const Json* w = payload.Get("winner"); w != nullptr && w->IsNumber())
						it->second->winner = static_cast<int>(w->numberValue);
					if (const Json* cn = payload.Get("chara_name"); cn != nullptr && cn->IsArray() && !cn->arrayValue.empty())
						it->second->charaName = *cn;
					const std::string saveErr = payload.GetString("save_error", "");
					if (!saveErr.empty() && !offline)
					{
						const std::string msg = Trf("note.save_replay_failed", saveErr.c_str());
						if (!Contains(it->second->note, msg))
							it->second->note = it->second->note.empty() ? msg : it->second->note + "; " + msg;
					}
					it->second->repCount = static_cast<int>(cap->replays.size());
				}
			}
			dirty_.store(true);
			LogInfo("match ended job=%s match=%d ending=%s rep=%s total_reps=%zu (session continues)",
				jobId.c_str(), matchIndex, payload.GetString("ending", "").c_str(),
				repName.empty() ? "(none)" : repName.c_str(), cap->replays.size());
			return;
		}
		HandleReplayOnly(jobId, payload, now);
	}

	void HandleEvent(const Json& ev, double now)
	{
		const std::string etype = ev.GetString("type", "");
		const std::string jobId = ev.GetString("job", "");
		const double evTime = ev.GetNumber("time", 0.0);
		const double age = evTime > 0.0 ? (now - evTime) : 0.0;
		const bool stale = evTime > 0.0 && age > kEventMaxAgeSeconds;
		Json payload = Json::MakeObject();
		if (const Json* p = ev.Get("payload"); p != nullptr && p->IsObject())
			payload = *p;
		LogInfo("event %s job=%s age=%.2fs stale=%d", etype.c_str(), jobId.c_str(), age, stale ? 1 : 0);

		if (etype == "prepare")
		{
			if (stale)
				return;
			bool enabled = true;
			std::shared_ptr<CaptureState> cap;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				enabled = settings_.enabled;
				cap = capture_;
			}
			if (!enabled)
			{
				LogInfo("recording disabled in settings; prepare ignored");
				return;
			}
			const bool offline = payload.GetBool("offline", false);
			if (cap)
			{
				if (cap->job == jobId)
				{
					if (offline && !cap->offline)
					{
						cap->offline = true;
						WriteCaptureMeta(*cap, false, 0.0);
					}
					return;
				}
				StopAndFinalizeActive("new series started", now, false);
			}
			StartMatchCapture(jobId, offline, now);
		}
		else if (etype == "started")
		{
			std::shared_ptr<CaptureState> cap;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				cap = capture_;
			}
			if (cap && cap->job == jobId)
			{
				cap->hasStartedEvent = true;
				cap->startedEventEpoch = now;
				const int matchIndex = payload.GetInt("match_index", cap->matchesStarted + 1);
				if (matchIndex > cap->matchesStarted)
					cap->matchesStarted = matchIndex;
				WriteCaptureMeta(*cap, false, 0.0);
				{
					std::lock_guard<std::recursive_mutex> lk(stateMutex_);
					auto it = byUid_.find(cap->entryUid);
					if (it != byUid_.end())
						it->second->matches = std::max(cap->matchesStarted, cap->matchesEnded);
				}
				dirty_.store(true);
				LogInfo("match started job=%s match=%d (capture active for %.2fs)", jobId.c_str(), matchIndex,
					now - cap->startedEpoch);
			}
		}
		else if (etype == "ended")
		{
			HandleEnded(jobId, payload, now, stale);
		}
		else if (etype == "finish")
		{
			std::shared_ptr<CaptureState> cap;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				cap = capture_;
			}
			if (cap && cap->job == jobId)
			{
				const std::string reason = payload.GetString("reason", "");
				StopAndFinalizeActive(reason.empty() ? "series ended" : reason, now, false);
			}
		}
		else if (etype == "abort")
		{
			std::shared_ptr<CaptureState> cap;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				cap = capture_;
			}
			if (cap && cap->job == jobId)
				StopAndFinalizeActive("cancelada", now, true);
		}
		else if (etype == "shutdown")
		{
			std::shared_ptr<CaptureState> cap;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				cap = capture_;
				if (cap)
					cap->note = "game closed during recording";
			}
			if (cap)
				StopAndFinalizeActive("jogo fechado", now, false);
		}
	}

	std::pair<bool, std::string> HandleCommand(const std::string& name, const std::string& arg, double now)
	{
		(void)arg;
		if (name == "test")
		{
			Settings settings;
			bool busy = false;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				busy = capture_ != nullptr;
				settings = settings_;
			}
			if (busy)
				return { false, std::string(Tr("cmd.recording_busy")) };
			const std::string jobId = "test-" + LocalTimeStamp(static_cast<int64_t>(now), "%Y%m%d-%H%M%S");
			std::shared_ptr<JobEntry> entry;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				entry = MakeEntry(jobId, "test", settings);
				RegisterEntryLocked(entry);
			}
			std::string err;
			auto cap = StartCapture(jobId, "test", settings, entry->uid, now, err);
			if (!cap)
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				entry->status = "failed";
				entry->title = Tr("test.title");
				entry->error = err;
				entry->finishedEpoch = NowUnixDouble();
				lastError_ = TruncateText(Trf("err.test_failed", err.c_str()), kMaxInternalText);
				SaveHistoryLocked();
				dirty_.store(true);
				return { false, Trf("err.test_failed", TruncateText(err, 120).c_str()) };
			}
			cap->hasStopAt = true;
			cap->stopAt = now + static_cast<double>(kTestSeconds);
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				capture_ = cap;
			}
			dirty_.store(true);
			LogInfo("capture test started job=%s duration=%ds raw=%s", jobId.c_str(), kTestSeconds,
				DisplayPath(cap->rawPath).c_str());
			return { true, Trf("cmd.test_started", kTestSeconds) };
		}
		if (name == "open_folder")
		{
			std::wstring outDir;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				outDir = ResolveOutputDir(settings_.outputDir);
			}
			if (ShellOpenFolder(outDir))
				return { true, Trf("cmd.folder_opened", DisplayPath(outDir).c_str()) };
			return { false, std::string(Tr("cmd.folder_open_failed")) };
		}
		return { false, Trf("cmd.unknown", name.c_str()) };
	}

	void ApplyState(const Json& state, double now)
	{
		const std::string session = state.GetString("session", "");
		if (session.empty())
			return;

		bool sessionChanged = false;
		bool previousSession = false;
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			if (session != session_)
			{
				sessionChanged = true;
				previousSession = !session_.empty();
			}
		}
		if (sessionChanged)
		{
			if (previousSession)
			{
				LogInfo("new Lua session %s", session.c_str());
				std::shared_ptr<CaptureState> cap;
				{
					std::lock_guard<std::recursive_mutex> lk(stateMutex_);
					cap = capture_;
					if (cap)
						cap->note = Tr("note.lua_restarted");
				}
				if (cap)
					StopAndFinalizeActive("Lua session restarted", now, false);
			}
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			session_ = session;
			ackEvent_ = 0;
			cmdSeq_ = 0;
			cmdResult_ = Json();
			dirty_.store(true);
		}

		if (const Json* st = state.Get("settings"); st != nullptr && st->IsObject())
			ApplySettings(*st);

		std::vector<std::pair<int64_t, const Json*>> pending;
		if (const Json* evs = state.Get("events"); evs != nullptr && evs->IsObject())
		{
			for (const auto& kv : evs->objectValue)
			{
				const Json& ev = kv.second;
				if (!ev.IsObject())
					continue;
				const Json* idp = ev.Get("id");
				if (idp == nullptr || !idp->IsNumber())
					continue;
				const int64_t eid = static_cast<int64_t>(idp->numberValue);
				if (eid > ackEvent_)
					pending.emplace_back(eid, &ev);
			}
		}
		std::sort(pending.begin(), pending.end(),
			[](const std::pair<int64_t, const Json*>& a, const std::pair<int64_t, const Json*>& b)
			{ return a.first < b.first; });
		for (const auto& pr : pending)
		{
			int64_t ack = 0;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				ack = ackEvent_;
			}
			if (pr.first <= ack)
				continue;
			try
			{
				HandleEvent(*pr.second, now);
			}
			catch (...)
			{
				LogError("internal error processing add-on event");
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				lastError_ = Tr("err.internal_event");
			}
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				ackEvent_ = std::max(ackEvent_, pr.first);
			}
			dirty_.store(true);
		}

		if (const Json* cmd = state.Get("cmd"); cmd != nullptr && cmd->IsObject())
		{
			const int64_t cseq = cmd->GetInt64("seq", 0);
			if (cseq > cmdSeq_ && cseq > 0)
			{
				const std::string name = cmd->GetString("name", "");
				const std::string arg = cmd->GetString("arg", "");
				auto result = HandleCommand(name, arg, now);
				Json cr = Json::MakeObject();
				cr.Set("seq", cseq);
				cr.Set("ok", result.first);
				cr.Set("message", result.second);
				cr.Set("at", NowUnixDouble());
				{
					std::lock_guard<std::recursive_mutex> lk(stateMutex_);
					cmdSeq_ = cseq;
					cmdResult_ = cr;
				}
				dirty_.store(true);
				LogInfo("command %s seq=%lld -> ok=%d (%s)", name.c_str(), static_cast<long long>(cseq),
					result.first ? 1 : 0, result.second.c_str());
			}
		}
	}

	void CheckCaptureTimers(double now)
	{
		std::shared_ptr<CaptureState> cap;
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			cap = capture_;
		}
		if (!cap)
			return;
		if (cap->kind == "test")
		{
			if (cap->hasStopAt && now >= cap->stopAt)
				StopAndFinalizeActive("test finished", now, false);
			return;
		}
		if (now - cap->startedEpoch > kMaxCaptureSeconds)
		{
			cap->note = Tr("note.max_capture_time");
			StopAndFinalizeActive("maximum capture time", now, false);
			return;
		}
		if (!session_.empty() && lastStateEpoch_ > 0.0 && (now - lastStateEpoch_) > kStaleTimeoutSeconds)
		{
			cap->note = Tr("note.heartbeat_lost");
			StopAndFinalizeActive("heartbeat perdido", now, false);
			return;
		}
		if (cap->recorder && cap->recorder->FatalFailed())
		{
			const std::string fatal = cap->recorder->FatalMessage();
			cap->note = fatal.empty() ? Tr("note.recording_interrupted") : Trf("note.recording_interrupted_detail", fatal.c_str());
			if (cap->endedEpoch <= 0.0)
			{
				cap->endedEpoch = now;
				cap->hasEnded = true;
			}
			StopAndFinalizeActive("recording failed", now, false);
		}
	}

	// -------- finalization worker --------

	static std::string SettingFromReportOr(const Json& report, const char* key, const std::string& fallback)
	{
		if (!report.IsObject())
			return fallback;
		const std::string val = report.GetString(key, "");
		return val.empty() ? fallback : val;
	}

	void FinalizeTaskRun(FinalizeTask& task)
	{
		std::shared_ptr<CaptureState> cap = task.cap;
		if (!cap)
			return;
		const std::string jobId = cap->job;
		const std::string kind = cap->kind;
		const Settings settings = cap->settings;
		Json report = cap->report.IsObject() ? cap->report : Json::MakeObject();

		if (kind == "match")
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			auto it = pendingReplays_.find(jobId);
			if (it != pendingReplays_.end())
			{
				Json pending = it->second;
				pendingReplays_.erase(it);
				const std::string pendRep = pending.GetString("rep_name", "");
				bool dup = false;
				for (const ReplayAttachment& att : cap->replays)
				{
					if (!pendRep.empty() && att.repName == pendRep)
					{
						dup = true;
						break;
					}
				}
				if (!dup && (!pendRep.empty() || !pending.GetBool("offline", false)))
				{
					ReplayAttachment att;
					att.repName = pendRep;
					att.report = pending;
					att.matchIndex = pending.GetInt("match_index", cap->matchesEnded + 1);
					att.offline = pending.GetBool("offline", false);
					att.savedEpoch = NowUnixDouble();
					cap->matchesEnded = std::max(cap->matchesEnded, att.matchIndex);
					cap->replays.push_back(att);
					if (cap->repName.empty() && !pendRep.empty())
						cap->repName = pendRep;
				}
				if (report.objectValue.empty())
				{
					report = pending;
					cap->report = report;
				}
			}
		}

		std::vector<std::string> noteParts;
		bool replayProblem = false;
		if (!cap->audioNote.empty())
			noteParts.push_back(cap->audioNote);
		if (!cap->note.empty())
			noteParts.push_back(cap->note);
		if (task.reason == "recovered")
			noteParts.push_back(Tr("note.recovered"));

		std::string errorText;
		std::wstring videoPath;
		std::vector<std::wstring> repPaths;
		Json repsJson = Json::MakeArray();
		double duration = 0.0;
		int64_t size = 0;
		int outWidth = 0;
		int outHeight = 0;
		const std::string fmt = settings.format == "mkv" ? "mkv" : "mp4";
		const std::string encode = settings.encode == "encode" ? "encode" : "copy";
		const int crf = std::max(14, std::min(32, settings.crf));
		const std::wstring baseOutDir = ResolveOutputDir(settings.outputDir);
		bool outDirOk = EnsureDir(baseOutDir);
		if (!outDirOk)
			errorText = Trf("err.create_output_folder", static_cast<unsigned long>(GetLastError()));

		std::wstring sessionDir = baseOutDir;
		std::string folderBase;
		if (kind == "test")
		{
			folderBase = "capture_test_" + LocalTimeStamp(static_cast<int64_t>(cap->startedEpoch), "%Y%m%d-%H%M%S");
		}
		else
		{
			std::string stem;
			for (const ReplayAttachment& att : cap->replays)
			{
				if (!att.repName.empty())
				{
					stem = WideToUtf8(StemName(Utf8ToWide(att.repName)));
					break;
				}
			}
			if (stem.empty())
				stem = "UNI2_" + jobId;
			folderBase = SanitizeStem(stem);
			if (outDirOk)
			{
				sessionDir = UniqueDirPath(baseOutDir, folderBase);
				if (!EnsureDir(sessionDir))
				{
					if (errorText.empty())
						errorText = Trf("err.create_recording_folder", static_cast<unsigned long>(GetLastError()));
					outDirOk = false;
				}
			}
		}
		const std::string sanitized = SanitizeStem(folderBase);
		const std::string base = outDirOk ? UniqueOutputBase(sessionDir, sanitized, fmt) : sanitized;
		const std::wstring wbase = Utf8ToWide(base);
		const std::wstring wfmt = Utf8ToWide(fmt);
		const std::wstring rawPath = cap->rawPath;

		MediaInfo rawInfo;
		bool rawOk = ProbeMedia(rawPath, rawInfo);
		if (!rawOk || !rawInfo.hasVideo)
		{
			if (errorText.empty())
				errorText = Tr("err.invalid_capture");
			rawOk = false;
		}
		else if (rawInfo.duration < 0.4)
		{
			if (errorText.empty())
				errorText = Tr("err.capture_too_short");
			rawOk = false;
		}

		if (rawOk && errorText.empty())
		{
			const std::wstring partPath = JoinPath(sessionDir,
				L"." + wbase + L"." + std::to_wstring(GetCurrentProcessId()) + L"." + std::to_wstring(GetCurrentThreadId()) +
					L".part." + wfmt);
			const std::wstring finalVideo = JoinPath(sessionDir, wbase + L"." + wfmt);
			std::string remuxError;
			const bool ok = RemuxMedia(rawPath, partPath, fmt, encode, crf, remuxError, &cancelRequested_);
			if (cancelRequested_.load())
			{
				DeleteFileQuiet(partPath);
				LogInfo("finalization deferred job=%s (shutting down; raw capture kept)", jobId.c_str());
				return;
			}
			if (!ok)
			{
				errorText = Trf("err.export_video", remuxError.empty() ? Tr("err.unknown") : remuxError.c_str());
			}
			else if (!FileExists(partPath) || FileSize(partPath) < 1000)
			{
				errorText = Tr("err.final_file_missing");
			}
			else
			{
				MediaInfo outInfo;
				if (!ProbeMedia(partPath, outInfo) || !outInfo.hasVideo || outInfo.duration < 0.3)
				{
					errorText = Tr("err.final_video_invalid");
				}
				else if (!MoveFileReplace(partPath, finalVideo))
				{
					errorText = Trf("err.move_final_video", static_cast<unsigned long>(GetLastError()));
				}
				else
				{
					videoPath = finalVideo;
					duration = outInfo.duration;
					size = static_cast<int64_t>(FileSize(finalVideo));
					outWidth = outInfo.width;
					outHeight = outInfo.height;
					if (!outInfo.hasAudio)
						noteParts.push_back(Tr("note.no_audio_track"));
				}
			}
			DeleteFileQuiet(partPath);
		}
		if (outWidth <= 0 && rawOk)
		{
			outWidth = rawInfo.width;
			outHeight = rawInfo.height;
		}

		if (kind == "match" && outDirOk)
		{
			for (const ReplayAttachment& att : cap->replays)
			{
				const bool isOfflineAtt = att.offline;
				const std::string saveErr = att.report.GetString("save_error", "");
				if (!att.repName.empty())
				{
					const std::wstring wrep = BaseName(Utf8ToWide(att.repName));
					const std::wstring src = JoinPath(GetReplayDir(), wrep);
					if (FileExists(src) && FileSize(src) > 0)
					{
						const std::wstring dest = UniqueFilePath(sessionDir, wrep);
						if (CopyFileAtomic(src, dest))
						{
							repPaths.push_back(dest);
							Json item = Json::MakeObject();
							item.Set("name", WideToUtf8(wrep));
							item.Set("path", DisplayPath(dest));
							item.Set("rep_name", att.repName);
							item.Set("match_index", att.matchIndex > 0 ? att.matchIndex : static_cast<int>(repsJson.arrayValue.size()) + 1);
							item.Set("ending", att.report.GetString("ending", ""));
							item.Set("winner", att.report.GetInt("winner", -1));
							if (const Json* cn = att.report.Get("chara_name"); cn != nullptr && cn->IsArray())
								item.Set("chara_name", *cn);
							if (const Json* rb = att.report.Get("rep_bytes"); rb != nullptr && rb->IsNumber())
								item.Set("rep_bytes", static_cast<int64_t>(rb->numberValue));
							item.Set("offline", isOfflineAtt);
							repsJson.arrayValue.push_back(item);
						}
						else
						{
							replayProblem = true;
							noteParts.push_back(Trf("err.copy_replay_named", WideToUtf8(wrep).c_str(),
								static_cast<unsigned long>(GetLastError())));
						}
					}
					else
					{
						replayProblem = true;
						const std::string inner = saveErr.empty() ? WideToUtf8(wrep) : WideToUtf8(wrep) + "; " + saveErr;
						noteParts.push_back(Trf("err.replay_not_found_detail", inner.c_str()));
					}
				}
				else if (!isOfflineAtt)
				{
					replayProblem = true;
					noteParts.push_back(saveErr.empty() ? Tr("err.replay_not_saved")
						: Trf("err.replay_not_saved_detail", saveErr.c_str()));
				}
			}
			if (!cap->offline && cap->matchesEnded > 0 && repsJson.arrayValue.empty() && !replayProblem)
			{
				replayProblem = true;
				noteParts.push_back(Tr("note.no_replay_copied"));
			}
		}

		std::string finalStatus;
		if (kind == "match")
		{
			if (cap->offline)
				finalStatus = !videoPath.empty() ? "ok" : (!repPaths.empty() ? "partial" : "failed");
			else if (!videoPath.empty() && !repPaths.empty() && !replayProblem)
				finalStatus = "ok";
			else if (!videoPath.empty() || !repPaths.empty())
				finalStatus = "partial";
			else
				finalStatus = "failed";
			if (finalStatus == "partial" && !videoPath.empty() && repPaths.empty() && cap->matchesEnded == 0 && errorText.empty())
				noteParts.push_back(Tr("note.no_match_ended"));
		}
		else
		{
			finalStatus = videoPath.empty() ? "failed" : "ok";
		}

		if (finalStatus == "failed" && errorText.empty())
		{
			if (!noteParts.empty())
			{
				errorText = noteParts.front();
				noteParts.erase(noteParts.begin());
			}
			else
			{
				errorText = Tr("err.export_failed");
			}
		}
		std::vector<std::string> uniqueNotes;
		for (const std::string& n : noteParts)
		{
			if (n.empty())
				continue;
			if (std::find(uniqueNotes.begin(), uniqueNotes.end(), n) == uniqueNotes.end())
				uniqueNotes.push_back(n);
		}
		const std::string noteText = JoinStrings(uniqueNotes, "; ");

		const double now = NowUnixDouble();
		const std::string videoDisplay = videoPath.empty() ? std::string() : DisplayPath(videoPath);
		const std::string folderDisplay = DisplayPath(sessionDir);
		const std::string repDisplay = repPaths.empty() ? std::string() : DisplayPath(repPaths.front());
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			std::shared_ptr<JobEntry> entry;
			auto it = byUid_.find(cap->entryUid);
			if (it != byUid_.end())
				entry = it->second;
			if (!entry)
			{
				entry = MakeEntry(jobId, kind, settings);
				RegisterEntryLocked(entry);
			}
			entry->status = finalStatus;
			entry->video = videoDisplay;
			entry->rep = repDisplay;
			entry->reps = repsJson;
			entry->repCount = static_cast<int>(repsJson.arrayValue.size());
			entry->folder = kind == "test" ? DisplayPath(baseOutDir) : folderDisplay;
			entry->offline = cap->offline;
			entry->matches = std::max(cap->matchesStarted, cap->matchesEnded);
			entry->profile = settings.quality;
			entry->outWidth = outWidth;
			entry->outHeight = outHeight;
			entry->duration = std::round(duration * 1000.0) / 1000.0;
			entry->size = size;
			entry->format = fmt;
			entry->encode = encode;
			entry->crf = crf;
			entry->finishedEpoch = now;
			entry->title = kind == "test" ? base : folderBase;
			entry->error = errorText;
			entry->note = noteText;
			entry->repName = !cap->replays.empty() ? cap->replays.front().repName : std::string();
			if (const Json* rb = report.Get("rep_bytes"); rb != nullptr && rb->IsNumber())
				entry->repBytes = static_cast<int64_t>(rb->numberValue);
			const std::string repEnding = report.GetString("ending", "");
			if (!repEnding.empty())
				entry->ending = repEnding;
			if (const Json* w = report.Get("winner"); w != nullptr && w->IsNumber())
				entry->winner = static_cast<int>(w->numberValue);
			if (const Json* cn = report.Get("chara_name"); cn != nullptr && cn->IsArray() && !cn->arrayValue.empty())
				entry->charaName = *cn;
			SaveHistoryLocked();
			if (finalStatus == "ok")
				lastError_.clear();
			else if (finalStatus == "failed")
				lastError_ = TruncateText(Trf("err.export_failed_job", jobId.c_str(), errorText.c_str()), kMaxInternalText);
		}
		LogInfo("finalized job=%s kind=%s status=%s folder=%s video=%s reps=%d dur=%.2fs size=%lld err=%s note=%s",
			jobId.c_str(), kind.c_str(), finalStatus.c_str(), folderDisplay.c_str(),
			videoDisplay.empty() ? "-" : videoDisplay.c_str(),
			static_cast<int>(repsJson.arrayValue.size()), duration, static_cast<long long>(size),
			errorText.empty() ? "-" : errorText.c_str(), noteText.empty() ? "-" : noteText.c_str());

		if (!videoPath.empty())
		{
			DeleteFileQuiet(rawPath);
			DeleteFileQuiet(cap->metaPath);
		}
		else if (FileExists(rawPath))
		{
			const std::wstring rawName = BaseName(rawPath);
			const std::wstring failedName = ReplaceRawSuffix(rawName);
			const std::wstring failedRaw = JoinPath(g_workDir, failedName);
			if (failedRaw != rawPath && MoveFileReplace(rawPath, failedRaw))
				LogInfo("capture without final video kept for diagnostics: %s", DisplayPath(failedRaw).c_str());
		}
		dirty_.store(true);
	}

	static std::wstring ReplaceRawSuffix(const std::wstring& name)
	{
		const std::wstring needle = L"_raw.mkv";
		const size_t pos = name.rfind(needle);
		if (pos == std::wstring::npos)
			return name;
		return name.substr(0, pos) + L"_failed_raw.mkv";
	}

	void WorkerLoop()
	{
		for (;;)
		{
			FinalizeTask task;
			bool have = false;
			{
				std::unique_lock<std::mutex> qlk(queueMutex_);
				queueCv_.wait(qlk, [this] { return workerStop_ || !tasks_.empty(); });
				if (!tasks_.empty())
				{
					task = std::move(tasks_.front());
					tasks_.pop_front();
					have = true;
				}
				else if (workerStop_)
				{
					break;
				}
			}
			if (!have)
				continue;
			try
			{
				FinalizeTaskRun(task);
			}
			catch (...)
			{
				LogError("internal error during finalization job=%s", task.cap ? task.cap->job.c_str() : "?");
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				if (task.cap)
				{
					auto it = byUid_.find(task.cap->entryUid);
					if (it != byUid_.end())
					{
						it->second->status = "failed";
						it->second->error = "internal error during finalization";
						it->second->finishedEpoch = NowUnixDouble();
					}
				}
				lastError_ = "internal error during finalization";
				SaveHistoryLocked();
			}
			dirty_.store(true);
		}
		{
			std::lock_guard<std::mutex> qlk(queueMutex_);
			workerDone_ = true;
		}
		queueCv_.notify_all();
	}

	// -------- recovery --------

	void RecoverPending()
	{
		EnsureDir(g_workDir);
		std::vector<std::wstring> names = ListFiles(g_workDir, L"*_raw.mkv");
		std::sort(names.begin(), names.end());
		Settings current;
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			current = settings_;
		}
		const double now = NowUnixDouble();
		for (const std::wstring& name : names)
		{
			const std::wstring raw = JoinPath(g_workDir, name);
			if (!FileExists(raw))
				continue;
			const std::wstring metaPath = raw + L".json";
			const uint64_t size = FileSize(raw);
			if (size < 20000)
			{
				DeleteFileQuiet(raw);
				DeleteFileQuiet(metaPath);
				continue;
			}
			Json meta;
			bool metaValid = false;
			std::string text;
			if (ReadTextFile(metaPath, text, 4u * 1024u * 1024u))
			{
				std::string parseError;
				Json parsed = Json::Parse(text, &parseError);
				if (parsed.IsObject())
				{
					meta = parsed;
					metaValid = true;
				}
			}
			std::string derivedJob = WideToUtf8(StemName(name));
			if (derivedJob.size() > 4 && derivedJob.compare(derivedJob.size() - 4, 4, "_raw") == 0)
				derivedJob = derivedJob.substr(0, derivedJob.size() - 4);
			if (!metaValid)
			{
				meta = Json::MakeObject();
				meta.Set("job", derivedJob);
				meta.Set("kind", "match");
				meta.Set("settings", SettingsToJson(current));
				meta.Set("raw", DisplayPath(raw));
				meta.Set("rep_name", "");
				meta.Set("report", Json::MakeObject());
				WriteTextAtomic(metaPath, meta.Dump());
			}
			Settings settings = current;
			if (const Json* ms = meta.Get("settings"); ms != nullptr && ms->IsObject())
				settings = ParseSettings(*ms, current);
			std::string kind = meta.GetString("kind", "match");
			if (kind != "match" && kind != "test")
				kind = "match";
			std::string jobId = meta.GetString("job", "");
			if (jobId.empty())
				jobId = derivedJob;
			const Json* ended = meta.Get("ended_epoch");
			const bool hasEnded = ended != nullptr && ended->IsNumber();

			std::shared_ptr<JobEntry> entry;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				entry = MakeEntry(jobId, kind, settings);
				entry->status = "finalizing";
				entry->note = hasEnded ? std::string() : std::string(Tr("note.recording_interrupted"));
				RegisterEntryLocked(entry);
			}
			auto cap = std::make_shared<CaptureState>();
			cap->job = jobId;
			cap->kind = kind;
			cap->entryUid = entry->uid;
			cap->settings = settings;
			cap->rawPath = raw;
			cap->metaPath = metaPath;
			cap->startedEpoch = meta.GetNumber("started_epoch", 0.0);
			if (cap->startedEpoch <= 0.0)
				cap->startedEpoch = FileMtimeEpoch(raw);
			if (hasEnded)
			{
				cap->hasEnded = true;
				cap->endedEpoch = ended->numberValue;
			}
			if (const Json* rep = meta.Get("report"); rep != nullptr && rep->IsObject())
				cap->report = *rep;
			cap->repName = meta.GetString("rep_name", "");
			cap->audioNote = meta.GetString("audio_note", "");
			cap->offline = meta.GetBool("offline", false);
			cap->matchesStarted = meta.GetInt("matches_started", 0);
			cap->matchesEnded = meta.GetInt("matches_ended", 0);
			if (const Json* reps = meta.Get("replays"); reps != nullptr && reps->IsArray())
			{
				for (const Json& r : reps->arrayValue)
				{
					if (!r.IsObject())
						continue;
					ReplayAttachment att;
					att.repName = r.GetString("rep_name", "");
					att.matchIndex = r.GetInt("match_index", static_cast<int>(cap->replays.size()) + 1);
					att.offline = r.GetBool("offline", false);
					att.savedEpoch = r.GetNumber("saved_epoch", 0.0);
					if (const Json* rr = r.Get("report"); rr != nullptr && rr->IsObject())
						att.report = *rr;
					cap->replays.push_back(att);
				}
			}
			if (cap->repName.empty() && !cap->replays.empty())
				cap->repName = cap->replays.front().repName;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				entry->offline = cap->offline;
				entry->matches = std::max(cap->matchesStarted, cap->matchesEnded);
				entry->repCount = static_cast<int>(cap->replays.size());
				entry->profile = settings.quality;
			}
			cap->note = entry->note;
			cap->reason = "recovered";

			FinalizeTask task;
			task.cap = cap;
			task.reason = "recovered";
			task.stopEpoch = now;
			{
				std::lock_guard<std::mutex> qlk(queueMutex_);
				tasks_.push_back(std::move(task));
			}
			queueCv_.notify_one();
			LogInfo("recovery: finalization queued for %s job=%s", WideToUtf8(name).c_str(), jobId.c_str());
		}
	}

	void ScanUnpairedReplays()
	{
		const std::wstring replayDir = GetReplayDir();
		if (!IsDir(replayDir))
			return;
		std::vector<std::wstring> files = ListFiles(replayDir, L"*_MR-*.rep");
		if (files.empty())
			return;
		std::stable_sort(files.begin(), files.end(),
			[&](const std::wstring& a, const std::wstring& b)
			{ return FileMtimeEpoch(JoinPath(replayDir, a)) < FileMtimeEpoch(JoinPath(replayDir, b)); });
		Settings settings;
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			settings = settings_;
		}
		const std::wstring outDir = ResolveOutputDir(settings.outputDir);
		for (const std::wstring& fileName : files)
		{
			const std::wstring path = JoinPath(replayDir, fileName);
			bool known = false;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				const std::string utf8FileName = WideToUtf8(fileName);
				for (const auto& e : jobs_)
				{
					if (e->repName == utf8FileName || (!e->rep.empty() && BaseName(Utf8ToWide(e->rep)) == fileName))
					{
						known = true;
						break;
					}
					for (const Json& r : e->reps.arrayValue)
					{
						if (r.GetString("name", "") == utf8FileName ||
							BaseName(Utf8ToWide(r.GetString("rep_name", ""))) == fileName)
						{
							known = true;
							break;
						}
					}
					if (known)
						break;
				}
			}
			if (known)
				continue;
			if (!FileExists(path) || FileSize(path) <= 0)
				continue;
			const std::string utf8Name = WideToUtf8(fileName);
			const std::string jobFromTag = ExtractMrJobId(utf8Name);
			const std::string jobId = jobFromTag.empty() ? WideToUtf8(StemName(fileName)) : jobFromTag;
			std::shared_ptr<JobEntry> entry;
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				entry = MakeEntry(jobId, "match", settings);
			}
			entry->repName = utf8Name;
			const std::string stem = SanitizeStem(WideToUtf8(StemName(fileName)));
			const std::wstring sessionDir = UniqueDirPath(outDir, stem);
			if (!EnsureDir(sessionDir))
			{
				entry->status = "failed";
				entry->title = stem;
				entry->error = Trf("err.create_replay_folder", static_cast<unsigned long>(GetLastError()));
			}
			else
			{
				const std::wstring dest = UniqueFilePath(sessionDir, fileName);
				if (CopyFileAtomic(path, dest))
				{
					entry->status = "replay_only";
					entry->rep = DisplayPath(dest);
					entry->folder = DisplayPath(sessionDir);
					entry->title = stem;
					entry->matches = 1;
					entry->repCount = 1;
					Json item = Json::MakeObject();
					item.Set("name", WideToUtf8(BaseName(dest)));
					item.Set("path", entry->rep);
					item.Set("rep_name", utf8Name);
					item.Set("match_index", 1);
					item.Set("rep_bytes", static_cast<int64_t>(FileSize(dest)));
					item.Set("offline", false);
					entry->reps.arrayValue.push_back(item);
					entry->note = Tr("note.replay_recovered");
				}
				else
				{
					entry->status = "failed";
					entry->title = stem;
					entry->error = Trf("err.copy_replay_code", static_cast<unsigned long>(GetLastError()));
				}
			}
			entry->finishedEpoch = NowUnixDouble();
			{
				std::lock_guard<std::recursive_mutex> lk(stateMutex_);
				RegisterEntryLocked(entry);
				dirty_.store(true);
			}
			LogInfo("orphan replay imported: %s -> %s", utf8Name.c_str(),
				entry->rep.empty() ? entry->error.c_str() : entry->rep.c_str());
		}
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			SaveHistoryLocked();
		}
	}

	// -------- host.json --------

	Json BuildHostJson()
	{
		const double now = NowUnixDouble();
		std::lock_guard<std::recursive_mutex> lk(stateMutex_);
		std::vector<std::shared_ptr<JobEntry>> sorted = jobs_;
		std::stable_sort(sorted.begin(), sorted.end(),
			[](const std::shared_ptr<JobEntry>& a, const std::shared_ptr<JobEntry>& b)
			{ return a->createdEpoch > b->createdEpoch; });
		Json jobsOut = Json::MakeArray();
		for (size_t i = 0; i < sorted.size() && i < kMaxJobsInHostJson; ++i)
			jobsOut.arrayValue.push_back(EntryToJson(*sorted[i]));

		Json data = Json::MakeObject();
		data.Set("proto", kProto);
		data.Set("host_pid", static_cast<int>(GetCurrentProcessId()));
		data.Set("host_version", kNativeVersion);
		data.Set("updated_epoch", now);
		data.Set("updated_mono", NowSteadySeconds());
		data.Set("lua_session", session_);
		data.Set("ack_event", ackEvent_);
		data.Set("cmd_seq", cmdSeq_);
		if (cmdResult_.IsObject())
			data.Set("cmd_result", cmdResult_);
		else
			data.Set("cmd_result", Json());

		std::string state = "idle";
		std::string statusText = Tr("status.waiting");
		std::string detail;
		Json activeJob;
		double elapsed = 0.0;
		int activeMatches = 0;
		int activeReps = 0;
		bool activeOffline = false;
		if (capture_)
		{
			activeJob = Json(capture_->job);
			elapsed = std::max(0.0, now - capture_->startedEpoch);
			activeMatches = std::max(capture_->matchesStarted, capture_->matchesEnded);
			activeReps = static_cast<int>(capture_->replays.size());
			activeOffline = capture_->offline;
			if (capture_->kind == "test")
			{
				state = "test";
				statusText = Tr("status.test");
				const double remaining = capture_->hasStopAt ? std::max(0.0, capture_->stopAt - now) : 0.0;
				detail = Trf("status.remaining", remaining);
			}
			else
			{
				state = "capturing";
				statusText = activeOffline ? Tr("status.recording_offline") : Tr("status.recording_online");
				if (activeMatches > 0)
					detail = Trf("status.match_replays", activeMatches, activeReps);
				else
					detail = "Job " + capture_->job;
			}
		}
		else
		{
			bool pending = false;
			for (const auto& e : jobs_)
			{
				if (e->status == "finalizing" || e->status == "encoding")
				{
					pending = true;
					break;
				}
			}
			if (pending)
			{
				state = "encoding";
				statusText = Tr("status.exporting");
				detail.clear();
			}
		}
		data.Set("state", state);
		data.Set("status_text", statusText);
		data.Set("detail", detail);
		data.Set("active_job", activeJob);
		data.Set("capture_elapsed", elapsed);
		data.Set("active_matches", activeMatches);
		data.Set("active_reps", activeReps);
		data.Set("active_offline", activeOffline);
		data.Set("output_dir", DisplayPath(outputDir_));
		data.Set("jobs", jobsOut);
		data.Set("last_error", lastError_);

		Json hc = Json::MakeObject();
		hc.Set("geometry", "backbuffer");
		hc.Set("offset", "0,0");
		hc.Set("audio", g_isWine ? Tr("hostconfig.audio_wine") : Tr("hostconfig.audio_wasapi"));
		hc.Set("audio_only_game", true);
		hc.Set("audio_fallback", Tr("hostconfig.audio_fallback"));
		hc.Set("encoder", Tr("hostconfig.encoder"));
		data.Set("host_config", hc);
		return data;
	}

	void WriteHostJson()
	{
		dirty_.store(false);
		const Json data = BuildHostJson();
		const double mono = NowSteadySeconds();
		lastHostWriteMono_ = mono;
		if (!WriteTextAtomic(JoinPath(g_ipcDir, L"host.json"), data.Dump()))
		{
			if (mono - lastHostFailLog_ >= 5.0)
			{
				lastHostFailLog_ = mono;
				LogWarn("failed to write host.json; retrying in %.1fs", kHostJsonInterval);
			}
		}
	}

	// -------- main loop --------

	void TickOnce()
	{
		const double now = NowUnixDouble();
		const std::wstring statePath = JoinPath(g_ipcDir, L"state.json");
		WIN32_FILE_ATTRIBUTE_DATA fad = {};
		if (GetFileAttributesExW(statePath.c_str(), GetFileExInfoStandard, &fad))
		{
			const uint64_t size = (static_cast<uint64_t>(fad.nFileSizeHigh) << 32) | fad.nFileSizeLow;
			const int64_t mtime = (static_cast<int64_t>(fad.ftLastWriteTime.dwHighDateTime) << 32) |
				fad.ftLastWriteTime.dwLowDateTime;
			if (!haveStateStamp_ || size != lastStateSize_ || mtime != lastStateMtime_)
			{
				std::string text;
				if (ReadTextFile(statePath, text, 4u * 1024u * 1024u))
				{
					std::string parseError;
					Json state = Json::Parse(text, &parseError);
					if (state.IsObject() && state.GetInt("proto", 0) == kProto)
					{
						// So grava o stamp depois de ler um JSON valido: se o add-on estiver no meio da
						// escrita (arquivo truncado/parcial), o proximo tick tenta ler de novo.
						haveStateStamp_ = true;
						lastStateSize_ = size;
						lastStateMtime_ = mtime;
						{
							std::lock_guard<std::recursive_mutex> lk(stateMutex_);
							lastStateEpoch_ = now;
						}
						ApplyState(state, now);
					}
				}
			}
		}
		if (!unpairedScanned_ && (!session_.empty() || (NowSteadySeconds() - startedMono_) > 3.0))
		{
			unpairedScanned_ = true;
			ScanUnpairedReplays();
		}
		CheckCaptureTimers(now);
		const double mono = NowSteadySeconds();
		if (dirty_.load() || (mono - lastHostWriteMono_) >= kHostJsonInterval)
			WriteHostJson();
	}

	void LoopThreadMain()
	{
		while (!stopLoop_.load())
		{
			TickOnce();
			std::this_thread::sleep_for(std::chrono::milliseconds(kLoopSleepMs));
		}
	}

	bool Start()
	{
		if (started_.load())
			return true;
		EnsureDir(g_ipcDir);
		EnsureDir(g_workDir);
		settings_ = Settings();
		SetLanguage(settings_.language);
		outputDir_ = ResolveOutputDir(settings_.outputDir);
		LoadHistory();
		CleanupStaleParts();
		dirty_.store(false);
		startedMono_ = NowSteadySeconds();

		workerStop_ = false;
		workerDone_ = false;
		cancelRequested_.store(false);
		workerThread_ = std::thread(&Impl::WorkerLoop, this);

		RecoverPending();
		WriteHostJson();

		stopLoop_.store(false);
		loopThread_ = std::thread(&Impl::LoopThreadMain, this);
		started_.store(true);
		LogInfo("native controller ready (v%s, wine=%d)", kNativeVersion, g_isWine ? 1 : 0);
		return true;
	}

	bool Shutdown()
	{
		if (!started_.exchange(false))
			return true;
		stopLoop_.store(true);
		if (loopThread_.joinable())
			loopThread_.join();

		bool hasCapture = false;
		{
			std::lock_guard<std::recursive_mutex> lk(stateMutex_);
			hasCapture = capture_ != nullptr;
		}
		if (hasCapture)
			StopAndFinalizeActive("controller shutdown", NowUnixDouble(), false);

		AudioCapture::Instance().Shutdown();

		{
			std::lock_guard<std::mutex> qlk(queueMutex_);
			workerStop_ = true;
		}
		queueCv_.notify_all();

		bool done = false;
		{
			std::unique_lock<std::mutex> qlk(queueMutex_);
			done = queueCv_.wait_for(qlk, std::chrono::milliseconds(static_cast<int>(kShutdownGraceSeconds * 1000.0)),
				[this] { return workerDone_; });
			if (!done)
			{
				cancelRequested_.store(true);
				tasks_.clear();
			}
		}
		if (!done)
		{
			LogWarn("shutting down: cancelling finalization in progress (raw capture will be recovered on next start)");
			std::unique_lock<std::mutex> qlk(queueMutex_);
			done = queueCv_.wait_for(qlk, std::chrono::milliseconds(15000), [this] { return workerDone_; });
			if (!done)
			{
				LogError("shutting down: waiting for finalization worker to finish");
				queueCv_.wait(qlk, [this] { return workerDone_; });
			}
		}
		if (workerThread_.joinable())
			workerThread_.join();
		WriteHostJson();
		LogInfo("controller stopped");
		return true;
	}
};

Controller::Controller() : impl_(std::make_unique<Impl>())
{
}

Controller::~Controller()
{
	if (impl_)
		impl_->Shutdown();
}

bool Controller::Start()
{
	return impl_->Start();
}

bool Controller::Shutdown()
{
	return impl_->Shutdown();
}
