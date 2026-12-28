# Architecture

Match Recorder has two parts running inside the game process (`uni2.exe`), loaded by UNI2
Improvement Mod:

1. **`addon/main.lua`** — Lua add-on: F1 UI, HUD, online and offline match detection, continuous
   session across rematches, events/commands and `uni2.replay.save_record`.
2. **`MatchRecorderCore.dll`** — 32-bit native DLL (Win32 x86) registered as `Native` in `addon.ini`.
   It is the controller, video/audio capture and encoder (static FFmpeg/libx264).

They exchange two JSON files in `UNI2-IM/Addons/MatchRecorder/ipc/` (`state.json` and `host.json`).
The protocol is described in [IPC.md](IPC.md).

```
┌────────────────────────────── uni2.exe (UNI2-IM) ──────────────────────────────┐
│                                                                                 │
│  addon/main.lua (UI, HUD, scenes, session, i18n)                                │
│    │  writes ipc/state.json (events immediately + heartbeat ~1 s)              │
│    │  reads ipc/host.json (~500 ms, ack_event, cmd_result, jobs)               │
│    │  saves .rep via uni2.replay.save_record(record, "MR-"..job, "", "")        │
│    ▼                                                                             │
│  MatchRecorderCore.dll (MatchRecorderCore v1.3.0, API v7)                       │
│    Controller (thread)                                                          │
│      ├─ reads state.json only when size/mtime change → ack_event                │
│      ├─ applies settings (including language) and runs commands: test, open_folder │
│      ├─ timers: stop_at (test), stale (heartbeat), max capture                 │
│      ├─ publishes host.json (~1 s / immediately if dirty), history, last_error │
│      │  (localized through native i18n catalog: en / pt-BR / es)               │
│      └─ finalization worker (separate thread)                                  │
│    Recorder (capture)                                                           │
│      ├─ D3D9 Present hook (vtable[17], chained to the mod's Present)            │
│      ├─ backbuffer → staging pool → encode thread (LockRect + sws_scale)        │
│      ├─ GPU downscale (StretchRect 720p) when the profile asks                  │
│      ├─ audio: Wine mmdevapi hook | Windows WASAPI process loopback             │
│      └─ libx264 (1 thread) + AAC → work/<job>_<seq>_raw.mkv                     │
│    AudioCapture                                                                 │
│      ├─ Wine: IAudioRenderClient vtable (mmdevapi.dll)                          │
│      └─ Windows: process loopback (target = current PID) → device fallback     │
│                                                                                 │
└─────────────────────────────────────────────────────────────────────────────────┘
        │ finalization (worker)
        ▼
  ~/Videos/UNI2-Recordings/<series>/<series>.mp4|mkv  +  <match replay>.rep ...   [or configured folder]
```

---

## 1. Lua add-on (`addon/main.lua`)

- **Local phases**: `idle` → `armed` (session prepared) → `recording` (capture running; may be between
  matches waiting for a rematch) → `ending` (series finished, waiting for the DLL to finalize).
- **Continuous session**: one session = one `job.id` (`YYYYMMDD-HHMMSS`) and a single capture. Each
  match in the session (including rematches) emits `started` with an increasing `match_index`. The end
  of each match emits `ended` (with the `.rep`, if any) and **does not** end the capture. The session
  only ends with `finish`.

### Localization (Lua)

- All user-facing strings live in the `I18N` table with three language blocks: `en` (default),
  `["pt-BR"]` and `es`. `normalize_language()` maps `pt`, `pt_br`, `pt-br`, `es`, `es-es` to the
  canonical codes and falls back to `en`.
- `cfg.language` is loaded from `[MatchRecorder] Language` (default `"en"`), persisted by
  `update_setting("language", ...)` and sent in `state.settings.language` so the native controller can
  localize its own messages with the same language.
- `L(key, ...)` formats the translated string (falling back to `en`, then to the key). Missing
  format arguments are handled via `pcall(string.format, ...)`.
- The Language selector is in F1 → Settings (English / Português (Brasil) / Español); switching it
  updates the UI immediately and extends the config section.

### Online

- Mod host events (via `uni2.on`):
  - `game_started` → if there is no session, creates one (`start_session` + `begin_match`); if a
    session is in `recording` between matches, starts the next match in the same capture
    (`match_index+1`); if it is in `ending`, only creates a new session 0.3 s after `finish` (avoids
    duplicates).
  - `game_ended(report)` → saves the replay with
    `uni2.replay.save_record(record, "MR-"..job_id, "", "")` (all replays of the series use the same
    tag; the game generates distinct names per match), emits `ended` with `match_index`, `ending`,
    `winner`, `chara`, `steam_id`, `rep_name`, etc., and keeps the phase `recording` (capture goes on).
  - If `game_ended` arrives without an active session (add-on loaded mid-match), saves the replay with
    `no_capture=true` (the DLL copies it as `replay_only`) and returns to `idle` after finalization.
- **Polling fallback** (lost events): scene 15 (`ROOM_BATTLE_START`, online, not training/spectating)
  prepares a new session when idle; scene 1 in an online match starts/continues the match in the
  active session.
- **End of series** (`finish`):
  - back to lobby/menu/network/replay/boot (`scenes 49, 5, 3, 46, 2, 11`) for ≥ 0.3 s;
  - persistent `WinDemo` (scene 12) for ≥ 25 s (the online victory screen normally leaves to the lobby
    before that; if the game gets stuck there, ends the series);
  - leaving the match before combat (`armed`) emits `abort` (discards the capture);
  - turning recording off in settings, `shutdown` or the DLL time limit.

### Offline (VS Player / VS CPU)

- The mod host only fires `game_started`/`game_ended` for online matches; offline is detected by
  polling in `frame`:
  `scene == 1 && in_match && !is_online() && !is_spectating() && !is_training() && battle_mode != 1`.
  `battle_mode` is read with `uni2.mem.read_rva_i32(0x5a5948)`: mode 1 = replay (ignored); training
  (3/4/5 or mode 0 except 1) is already covered by `is_training()`.
- 8 consecutive frames in offline battle:
  - no session / idle / ending → starts an offline session (`prepare {offline:true}`) + match 1;
  - offline session in `recording` without an active match → rematch: starts the next match
    (`match_index+1`, same capture);
  - online session in `recording` → finalizes the online series and starts the offline one on the next
    frame.
- End of an offline match: leaving the battle state for 12 frames with an active match emits a
  synthetic `ended` (`offline:true`, empty `rep_name`, `ending:"offline"`) and keeps the session
  waiting for a rematch.
- An offline rematch goes through scene 15 (transition) and back to scene 1; the session continues.
- No rematch for 30 s (`kOfflineRematchGrace`) or back to lobby/menu → `finish` (`offline end` /
  `returned to lobby/menu`). Offline normally does not generate a `.rep`; if the game saved one, the
  DLL attaches whatever exists. The offline result is a single series video in the folder.

### HUD, UI and settings

- **REC HUD**: `REC MM:SS` badge (164×28 logical px at 1280×720) fixed at `x=558, y=606` — centered
  above the GRD (base at y=634). Only shown with `Enabled` + `Hud` on, in `recording`, with an active
  match (`match_active`) and `in_match()`. Time shown is since the session start (`start_clock`).
- **UI**: `match_recorder` window (F1) with Recording, Settings and History tabs. Settings includes:
  - record automatically (online and offline);
  - show REC icon on HUD (toggle);
  - quality: **Light** (default), **Balanced**, **High**; FPS 30/60;
  - format MP4/MKV, Quick copy/Re-encode + CRF;
  - output folder;
  - language: English / Português (Brasil) / Español.
- **Settings**: `uni2.config` in section `[MatchRecorder]` (`Enabled`, `Hud`, `Quality`, `Fps`,
  `Format`, `Encode`, `Crf`, `OutputDir`, `Language`). `HudPos`/`TailSec` were removed (HUD is fixed;
  a series only ends with `finish`).
- **Commands** (via `cmd{seq,name,arg}`): `test` (5 s) and `open_folder`.
- **Optimized IPC**: `state.json` is rewritten on events/commands and about every 1 s (heartbeat); Lua
  reads `host.json` every ~500 ms and immediately after sending a command/event.

## 2. Native DLL (`native/`)

### Lifecycle

- Exports `UNI2_AddonInit(const Uni2AddonHost* host, const char* addonDir)` and
  `UNI2_AddonShutdown()` (`extern "C"`, `__stdcall`; exported undecorated via `-Wl,--kill-at`).
- `UNI2_AddonInit`: validates the API (`UNI2_ADDON_API_VERSION == 7`), calls `UtilInit`, registers
  frame, render and device lost/reset callbacks, creates and starts the `Controller` (which opens
  `ipc/` and `work/`, loads history, runs recovery and starts the finalization worker).
- `UNI2_AddonShutdown`: disables the Present hook via `setHookEnabled(target, false)`, calls
  `Controller::Shutdown()` (finalizes active capture, waits for the worker up to ~5 s, cancels the
  rest) and `AudioCapture::Shutdown()` (restores the Wine audio hook vtable).
- The mod calls `UNI2_AddonShutdown` in `DllMain(DLL_PROCESS_DETACH)` before `FreeLibrary`.

### Localization (native)

- `native/src/i18n.h` / `native/src/i18n.cpp` implement a message catalog with keys mapped to
  `en` (default), `pt-BR` and `es` strings:
  - `SetLanguage(code)` / `NormalizeLanguage(code)` select the active language (atomic index);
  - `Tr(key)` returns the localized string (missing keys fall back to English/the key);
  - `Trf(key, ...)` formats the localized string with printf-style arguments.
- The active language comes from `state.json` → `settings.language`; `Controller::ApplySettings()`
  calls `SetLanguage()` when the setting changes and on startup (`en` by default).
- All user-visible strings produced by the controller, recorder and audio capture (status text,
  details, command replies, notes, errors, `last_error`, history entries, `host_config`) go through
  `Tr`/`Trf`, so `host.json` is localized with the same language as the Lua UI.
- Logs (`work/native.log` and the mod log) are always English (`INFO`, `WARN`, `ERROR` prefixes) and
  are not localized.

### Video hook (D3D9)

- The DLL tries to install the hook from the frame callback and from the render callback
  (`host->createHook(vtable[17], MatchRecorderPresent, &original, "MatchRecorderPresent")`, retrying
  every 2 s).
- The game's `Present` (target) has the mod's gate; `createHook` chains our hook on top of the mod's
  Present. `original` points to the previous gate/trampoline.
- `MatchRecorderPresent` calls `Recorder::PresentCapture(device)` **before** `original`, to capture the
  game backbuffer without the mod's overlays, then forwards to `original`.
- Fallback: if the hook is not installed, the render callback (`registerRenderCallback`) calls
  `Recorder::RenderCallback`.
- `DeviceLost`/`DeviceReset` free/recreate capture resources (pool, RTs and fallback flag).

### Capture and encode (`recorder.cpp`)

- **Profiles** (`QualityProfile`):

  | Profile | Capture | Encode | swscale | x264 |
  |---|---|---|---|---|
  | `leve` (default) | 720p (GPU downscale) | 720p | `fast_bilinear` | `superfast`, CRF 20, 1 thread |
  | `equilibrado` | 720p (GPU downscale) | 720p | `bilinear` | `veryfast`, CRF 19, 1 thread |
  | `alto` | native (up to 1080p) | native | `bilinear` | `veryfast`, CRF 18, 1 thread |

  All use `tune=zerolatency`, GOP = `fps * 2`, no B-frames; configurable FPS (30/60).
- **Render thread** (`CaptureFrame`, called from `Present`):
  1. rate-limits (`nextCaptureQpc_`) and obtains the backbuffer (`GetBackBuffer`);
  2. if the profile asks for 720p and the backbuffer is larger, downscales on the GPU with
     `StretchRect(backbuffer → RT 720p, LINEAR/NONE)` and calls `GetRenderTargetData` into a
     `SYSTEMMEM` pool surface (3.7 MB instead of 8.3 MB); on failure, automatically falls back to
     direct native readback (`scalePathFailed_`, logs once) and recreates the pool at native size;
  3. if direct backbuffer readback fails, tries an intermediate RT (`StretchRect` + readback);
  4. queues a `QueuedFrame` with a `shared_ptr<StagingEntry>` (pool of 4 surfaces) — no `LockRect`,
     `memcpy` or encode on the render thread.
- **Encode thread** (`THREAD_PRIORITY_BELOW_NORMAL`, 1 thread):
  - `LockRect` + `sws_scale` (BGRA → YUV420P) + `UnlockRect`, returns the surface to the pool
    (`ReleaseStaging` → graveyard drained on the next frame, discarding old pool generations);
  - `libx264` (`preset`/`crf`/`tune`/`thread_count=1`) and `AAC` 192 kbps 48 kHz stereo;
  - audio: recycled buffers (`audioFree_`) in `OnAudioData`; the encode thread processes batches of up
    to 8 chunks per iteration; `swr_convert` to stereo 48 kHz planar float, silence in gaps by QPC;
  - pool exhausted (encoder behind) → frame dropped (`framesDropped_`), without blocking the render.
- **Raw file** (`work/<job>_<seq>_raw.mkv`): Matroska with H.264 video and AAC audio; metadata in
  `..._raw.mkv.json` for recovery.
- **Finalization** (`RemuxMedia`, on the worker): creates `.part.<pid>.<tid>.<fmt>` in the series
  folder and renames atomically at the end:
  - `encode=copy` (**Quick copy**): copies the H.264 stream (`-c:v copy`) and AAC; for MP4 applies
    `movflags=+faststart`. Fast, size of the raw capture.
  - `encode=encode` (**Re-encode**): decodes the raw H.264 and re-encodes with libx264 `preset=fast`,
    `crf` (14–32), GOP ≈ 2 s; copies/remuxes the AAC. Produces a smaller file.
  - Finalization is cancellable (`cancelRequested_`) so it does not block shutdown.
- **Validation**: `ProbeMedia` checks that the raw/final file has video and minimum duration (raw ≥
  0.4 s, final ≥ 0.3 s); otherwise the job is `failed`/`partial` with a descriptive `error`. If the
  final file has no audio, adds the note `no audio track` (localized via `note.no_audio_track`).

### Audio (`audio_capture.cpp`)

- Wine detection: `GetProcAddress(GetModuleHandleA("ntdll.dll"), "wine_get_version")`.
- **Wine/Proton** (`StartWine`):
  - creates an auxiliary WASAPI client (`IMMDeviceEnumerator` → `IAudioClient::Initialize` shared →
    `GetService(IAudioRenderClient)`) and reads the `IAudioRenderClient` vtable;
  - applies `VirtualProtect(PAGE_EXECUTE_READWRITE)` to the vtable page and swaps entries `3`
    (`GetBuffer`) and `4` (`ReleaseBuffer`) for hooks. The `ReleaseBuffer` hook copies the mix buffer
    (float32 stereo 48 kHz on Wine; other formats converted via libswresample) into an internal sink;
  - the game's `dsound`/`mmdevapi` mix contains only the game process audio. The host descriptor is
    `game audio (Wine DirectSound)`, `audio_only_game=true` (localized);
  - on shutdown, `RestoreWineHook()` restores the original vtable entries.
- **Real Windows** (`StartWindows`):
  1. **Process loopback** (`StartProcessLoopback`): `ActivateAudioInterfaceAsync` with
     `AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`,
     `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`, `TargetProcessId = GetCurrentProcessId()`,
     `ProcessLoopbackMode = INCLUDE_TARGET_PROCESS_TREE`,
     `AUDCLNT_STREAMFLAGS_LOOPBACK | EVENTCALLBACK | AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`.
     Captures only the game process (`game audio (process loopback)`, `audio_only_game=true`).
  2. **Fallback** (`StartDeviceLoopback`): default endpoint loopback
     (`AUDCLNT_STREAMFLAGS_LOOPBACK | EVENTCALLBACK`) if process loopback fails (e.g. Windows without
     support). `audio_only_game=false`; the controller records the note
     `audio from default device (not isolated per process)` in the job history (localized).
  3. If both fail, capture continues without audio and the note is `no audio: <error>` (localized).
- The audio descriptor and `audio_only_game` are published in `host_config` (`ipc/host.json`).

### Controller (`controller.cpp`)

- **Main loop** (`kLoopSleepMs = 50 ms`): only reads/parses `state.json` when size or mtime change
  (`GetFileAttributesExW`); the stamp is only saved after reading a valid `proto=1` JSON (if the add-on
  is mid-write, retries on the next tick). Applies settings (including language), processes events and
  commands, runs timers and publishes `host.json` (~1 s when idle, immediately when `dirty_`).
- **Events**: accepted by increasing `id`; the DLL replies with `ack_event`.
  - `prepare`: starts the series capture (`kind=match`); if another capture exists, finalizes the
    previous one ("new series started").
  - `started`: records one more match in the same capture (`matchesStarted`, `match_index`).
  - `ended`: attaches the `.rep`/report to the capture (`cap->replays`, `matchesEnded`, meta) without
    stopping the capture; a missing `.rep` stays pending (`pending_replays_`) to be consolidated at
    finalization. If the job is not active, falls back to `HandleReplayOnly` (copies the replay to its
    own folder; offline without `.rep` is ignored).
  - `finish`: stops the active capture and queues finalization ("series ended"/reason).
  - `abort`: cancels a capture (preparation that never became a match); `shutdown`: finalizes the
    active capture.
- **Timers and limits**:
  - `stale`: no renewed `state.json` for `kStaleTimeoutSeconds = 20 s` during an active capture stops
    and finalizes the capture (protects against closing the game / freezing).
  - `kMaxCaptureSeconds = 1800 s` (30 min) per capture.
  - `kEventMaxAgeSeconds = 8 s`: events older than that are marked *stale*.
  - `kTestSeconds = 5 s`: duration of the `test` command.
  - `kShutdownGraceSeconds = 5 s` for the finalization worker before cancelling.
- **Commands**:
  - `test`: starts a `kind=test` capture with `stop_at = now + 5 s`; final name
    `capture_test_YYYYMMDD-HHMMSS` in the output folder root. Reply:
    `Capture test started (5 s)` (localized).
  - `open_folder`: opens the effective output folder in the file manager (`ShellExecuteW`). Reply:
    `Folder opened: <path>` (localized).
  - Unknown: `cmd_result.ok=false` with `Unknown command: <name>` (localized).
- **Names and output folders**:
  - Test: `capture_test_<local time of capture>.<fmt>` (output folder root).
  - Series (`kind=match`): own folder `UniqueDirPath(baseOutDir, <stem of the series' 1st .rep or
    UNI2_<job>>)` (`_2`, `_3`, ... suffix on collision), containing:
    - video `<stem of the 1st .rep>.<fmt>` (or `UNI2_<job>.<fmt>` without a replay), via
      `UniqueOutputBase`;
    - each `.rep` of the series copied with its **original name** (collision suffix) via
      `CopyFileAtomic` (temporary + rename). Originals in `UNI2-IM/Replays` are never moved or deleted.
  - `replay_only`: own folder named after the replay stem (or `UNI2_<job>`), with the copied `.rep`.
  - `folder`, `reps[]`, `matches`, `rep_count`, `profile`, `out_width/out_height` are published in the
    job.
- **History** (`work/history.json`):
  - Keeps up to `kMaxHistoryEntries = 40` finished entries (`ok`, `partial`, `failed`, `replay_only`),
    sorted by newest creation; `kind=test` jobs are not included.
  - `host.json.jobs` publishes at most 12 recent jobs (includes tests and in-progress jobs) for the UI.
- **Recovery** (at controller start and during `Finished`):
  - `work/*_raw.mkv` larger than 20 KB become recovered jobs: uses the metadata `.json`
    (`offline`, `matches_started`, `matches_ended`, `replays[]`, `folder`, `profile`, ...) or rebuilds
    from the name; queues finalization with the note `recovered after controller restart` (localized).
  - Raw files < 20 KB and orphan `.json` files are deleted.
  - Old `.part.*` files are removed at startup (root and 1-level subfolders).
  - `ScanUnpairedReplays`: scans `UNI2-IM/Replays/*_MR-*.rep`; for each without a known job/copy,
    copies it to its own folder as `replay_only` (note
    `replay recovered (controller was not active at match end)`, localized), keeping the original file
    name.
- **Output folder**:
  - Empty = default: Wine → `Z:\home\<USER>\Videos\UNI2-Recordings` (displayed as
    `/home/<USER>/Videos/UNI2-Recordings` in JSON/UI); Windows → `CSIDL_MYVIDEO\UNI2-Recordings`
    (normally `%USERPROFILE%\Videos\UNI2-Recordings`).
  - Relative paths resolve against the home directory (`Z:\home\<USER>` on Wine, `%USERPROFILE%` on
    Windows); `~/...` and absolute Unix paths on Wine (`/...` → `Z:\...`) are accepted.
  - The folder is created if it does not exist (`EnsureDir`).
- **Logs**: `work/native.log` (local timestamp, English `WARN`/`ERROR` prefixes) and a mirror in the
  mod log via `host->log` (prefix `[MatchRecorder]`).

## 3. Runtime file formats

- `ipc/state.json` (Lua) and `ipc/host.json` (DLL; temporary + `MoveFileExW(REPLACE_EXISTING|WRITE_THROUGH)`).
- `work/<job>_<seq>_raw.mkv`: raw Matroska; `work/<job>_<seq>_raw.mkv.json`: metadata for recovery
  (`job`, `kind`, `uid`, `raw`, `offline`, `matches_started`, `matches_ended`, `replays[]`, `settings`,
  `started_epoch`, `ended_epoch`, `rep_name`, `report`, `note`, `reason`, `stop_epoch`, `audio_note`).
- Final output: `<series folder>/<stem>.mp4|mkv` + `<series folder>/<replay>.rep` (one per match);
  temporary `.part` files are removed at the end.
- Finalization failure with raw capture preserved: the raw file is renamed to
  `work/<...>_failed_raw.mkv` (with `.json`) to avoid a recovery loop.

## 4. Safety and limits

- The add-on **never** moves, deletes or changes the game's replays (`UNI2-IM/Replays`) or `REP-DATA`;
  it only reads the `.rep` saved by the game itself with the `MR-` tag and copies it.
- The Present hook is chained to the mod hook and disabled before `FreeLibrary`; the Wine audio hook
  restores the original vtable entries on shutdown.
- The finalization worker uses `cancelRequested_` to cancel remux/re-encode and keep the raw capture
  for recovery when the game closes during export.

## Limitations and notes

- **Validation without the game** (Wine/GE-Proton 11-17): `tests/dll_harness.cpp` covers the event
  cycle, continuous session with rematch, offline session with 2 matches and per-session folder
  (and native localization via `MR_HARNESS_LANG`); `tests/capture_harness.cpp` uses a fake 1920×1080
  D3D9 device + DirectSound and validated `leve` 60 fps (360/360 frames, 0 drops, 720p + AAC,
  `status=ok`), `equilibrado` 30 fps MKV, `leve` with Re-encode, `alto` 1080p and the
  `StretchRect`/`GetRenderTargetData` fallbacks.
- **Real-game validation**: the real test on 2026-12-28 (v1.1.0) showed drops/hitches with 1080p
  capture + `veryfast`; therefore v1.2.0 made `leve` the default profile (720p `superfast`, 1 thread,
  GPU downscale, no `LockRect`/`memcpy` on the render thread). The full flow in real matches (offline
  detection, rematch scenes, HUD above the GRD, performance, localization in the real UI) still needs
  to be validated in-game.
- **Offline**: detection depends on the scenes/`in_match`/battle mode observed in the mod logs (scene
  1 = battle; scene 15 = rematch transition; 3/5/11 = menus; mode 1 = replay). If the game stays in
  scene 1 with `in_match=true` on the offline result screen, the match end is only detected when
  leaving it (the rematch continues in the same session).
- **Windows**: the process loopback path, device fallback, `SHGetFolderPathW` and `ShellExecuteW`
  compile for Win32, but were not executed on a real Windows machine in this environment. Process
  loopback requires Windows with support for `AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK` (Windows 10
  build 20348+/Windows 11); on unsupported versions the device fallback is used and recorded in
  `note`.
- **Legacy host**: the earlier external Python + ffmpeg + PipeWire/PulseAudio host was replaced by
  the native DLL in v1.1.0.
