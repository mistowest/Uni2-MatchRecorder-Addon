#pragma once

#include <windows.h>
#include <cstdint>
#include <string>
#include <vector>

// Forward declarations to keep this header light.
struct IAudioClient;
struct IAudioCaptureClient;
struct IMMDeviceEnumerator;

class AudioSink
{
public:
	virtual ~AudioSink() = default;
	// data == nullptr means silence lasting bytes / blockAlign frames.
	virtual void OnAudioData(const uint8_t* data, size_t bytes, int64_t qpc) = 0;
};

class AudioFormat
{
public:
	std::vector<uint8_t> raw;

	const WAVEFORMATEX* Wfx() const;
	uint16_t Tag() const;
	uint16_t Channels() const;
	uint32_t SampleRate() const;
	uint16_t BlockAlign() const;
	uint16_t BitsPerSample() const;
	bool Valid() const;
	std::string Describe() const;

	static AudioFormat FromWfx(const WAVEFORMATEX* wfx, size_t extraBytes = 0);
};

class AudioCapture
{
public:
	static AudioCapture& Instance();

	// Starts capture and reports the source format. On failure returns false and fills outError.
	bool Start(AudioSink* sink, AudioFormat& outFormat, std::string& outDesc, bool& outOnlyGame, std::string& outError);
	void Stop();
	void Shutdown();

	bool IsActive() const { return active_; }
	void PushAudio(const uint8_t* data, size_t bytes, int64_t qpc);

private:
	AudioCapture() = default;
	~AudioCapture() = default;
	AudioCapture(const AudioCapture&) = delete;
	AudioCapture& operator=(const AudioCapture&) = delete;

	bool StartWine(std::string& outError);
	bool StartWindows(std::string& outError);
	bool StartProcessLoopback(std::string& outError);
	bool StartDeviceLoopback(std::string& outError);
	bool EnsureWineHook(std::string& outError);
	void RestoreWineHook();
	void CaptureLoop();
	static DWORD WINAPI CaptureThreadProc(LPVOID param);
	friend struct AudioHookAccess;

	// Common state
	AudioSink* sink_ = nullptr;
	volatile bool active_ = false;
	mutable CRITICAL_SECTION sinkLock_ = {};
	bool syncInited_ = false;
	AudioFormat currentFormat_;
	std::string currentDesc_;
	bool currentOnlyGame_ = true;

	// Windows capture state
	std::string mode_;
	HANDLE captureEvent_ = nullptr;
	HANDLE captureThread_ = nullptr;
	IAudioClient* audioClient_ = nullptr;
	IAudioCaptureClient* audioCapture_ = nullptr;
	volatile bool running_ = false;
	uint64_t currentBlockAlign_ = 0;
};
