# Match Recorder

Add-on for **UNI2 Improvement Mod** (UNDER NIGHT IN-BIRTH II Sys:Celes) that automatically
records **online and offline** matches (VS Player / VS CPU) and exports the video (MP4 or MKV)
**paired with the `.rep` replays** in one folder per series, capturing game audio (with a documented Windows device-loopback fallback).

Everything runs inside the mod: a 32-bit native DLL (Win32 x86) with static FFmpeg/libx264 handles
capture, audio and encoding, and a Lua add-on provides the UI, HUD and match events. Works on Linux
via Proton/Wine and on Windows.

> Current version: **1.3.0** · License: **GPL-3.0** · See the [CHANGELOG](CHANGELOG.md).
>
> Documentation languages: **English (default)** ·
> [Português (Brasil)](docs/pt-BR/README.md) · [Español](docs/es/README.md)

---

## Match recording

Example match recorded with Match Recorder — **Misto-West (KAG)** vs **-Twister! (CHA)** (2026-12-28):

<video controls width="720" src="recordings/20261228-125920_008_Misto-West(KAG)_vs_-Twister!(CHA)_MR-20261228-125652/20261228-125920_008_Misto-West(KAG)_vs_-Twister!(CHA)_MR-20261228-125652.mp4"></video>

[▶ Watch the match video (MP4, ~156 MB)](<recordings/20261228-125920_008_Misto-West(KAG)_vs_-Twister!(CHA)_MR-20261228-125652/20261228-125920_008_Misto-West(KAG)_vs_-Twister!(CHA)_MR-20261228-125652.mp4>) ·
[Download the replay (.rep)](<recordings/20261228-125920_008_Misto-West(KAG)_vs_-Twister!(CHA)_MR-20261228-125652/20261228-125920_008_Misto-West(KAG)_vs_-Twister!(CHA)_MR-20261228-125652.rep>)

---

## Features

- Automatic recording of **online and offline** matches (VS Player / VS CPU); training, replay and
  spectating are ignored.
- **Continuous series**: one recording per series — rematches stay in the same video; recording only
  ends when you return to the lobby/menu, the series ends or the game closes. Each match in the
  series gets its own `.rep` saved and attached to the same folder.
- **Separate folders**: each series (or orphan replay) gets its own subfolder under
  `~/Videos/UNI2-Recordings/` with the video and the series' `.rep` files.
- Performance profiles **Light** (`leve`, default: 720p, `superfast`, 1 thread), **Balanced**
  (`equilibrado`: 720p, `veryfast`) and **High** (`alto`: native resolution, `veryfast`), with
  30 or 60 fps — to keep things consistent without lag or heavy CPU load.
- Video **MP4** (faststart) or **MKV**; **Quick copy** (remux) or **Re-encode** (libx264, CRF 14–32).
- **Game audio capture**:
  - Wine/Proton: hook on Wine's `mmdevapi.dll` captures the game's DirectSound mix.
  - Windows: WASAPI **process loopback** captures the game process; if unavailable, the add-on falls back to default-device loopback, which may include desktop audio and is noted in the recording history.
- In-game D3D9 backbuffer capture with a staging surface pool and GPU downscale (`StretchRect`); the
  render thread only reads the ready frame (no `LockRect`/`memcpy`) and encoding runs on 1 thread at
  below-normal priority.
- Saves each replay with the tag `MR-<job>` and copies the `.rep` into the series folder without
  changing or moving the original replays or `REP-DATA`.
- Background finalization without freezing the game; temporary `.part` files + atomic rename.
- History of the last 40 recordings, recovery of interrupted recordings and unpaired `MR-` replays.
- **F1 UI** with **Recording** and **Settings** tabs, styled after Rank Wars; recent recordings are shown inside the Recording tab, alongside a fixed central **REC**
  icon above the GRD during matches, with a show/hide option.
- **Localization**: English is the default language; **Português (Brasil)** and **Español** can be
  selected in F1 → Settings → Language. The choice is saved in `ModSettings.ini` (`Language`) and
  applies to the Lua UI/HUD and to the native controller's status text, command replies, notes and
  errors. Documentation is available in English plus `docs/pt-BR/` and `docs/es/`.

---

## Installation

Requirements: UNI2 Improvement Mod installed (the game is 32-bit; the DLL is Win32 x86) and the game
running with the mod.

### Option A — release package (GitHub Releases)

Download `MatchRecorder-<version>.zip` and extract its contents into:

- **Linux/Proton:** `.../steamapps/common/UNDER NIGHT IN-BIRTH II Sys Celes/UNI2-IM/Addons/`
- **Windows:** `...\UNDER NIGHT IN-BIRTH II Sys Celes\UNI2-IM\Addons\`

It should look like this:

```
UNI2-IM/Addons/MatchRecorder/
├── addon.ini
├── MatchRecorderCore.dll
├── main.lua
└── ui/
    └── logo.png
```

`ipc/` and `work/` are created automatically by the add-on at runtime.

### Option B — build from source

```bash
git clone https://github.com/mistowest/Uni2-MatchRecorder-Addon MatchRecorder
cd MatchRecorder
make deps       # builds the static FFmpeg/x264 libraries into third_party/dist
make build      # builds build/MatchRecorderCore.dll
make package    # builds and assembles dist/MatchRecorder-<version>.zip (+ .sha256)
```

`make deps` fetches the pinned FFmpeg and x264 source tarballs, verifies their SHA-256 checksums and
compiles the libraries used internally by the DLL. GitHub Releases do not publish a separate
FFmpeg/x264 dependency bundle: the release contains only the add-on ZIP and its checksum. To install,
extract the add-on ZIP (or copy `build/MatchRecorderCore.dll`, `addon/main.lua`, `addon/addon.ini` and
`addon/ui/logo.png`) into `UNI2-IM/Addons/MatchRecorder/`, or use your mod manager. Build
instructions, tests and release steps are in [docs/BUILD.md](docs/BUILD.md).

---

## Usage

1. Launch the game through Steam (Proton/GE-Proton on Linux, or native on Windows).
2. Press **F1** and open **Match Recorder** (mod / add-ons window).
3. In **Recording**:
   - **Test capture (5 s)** — records 5 seconds of the screen + game audio to validate the setup
     (saves `capture_test_YYYYMMDD-HHMMSS.*`).
   - **Open folder** — opens the output folder in the file manager.
   - List of the latest recordings with status.
4. In **Settings**:

| Option | Default | Description |
|---|---|---|
| Record matches automatically (online and offline) | on | Enables automatic recording for online and offline matches (VS Player / VS CPU) |
| Show REC icon on HUD | on | Fixed `REC MM:SS` badge centered above the GRD during matches; turn off to hide it |
| Quality | Light (`leve`) | **Light**: 720p, x264 `superfast`, CRF 20, 1 thread (lowest CPU usage). **Balanced**: 720p, `veryfast`, CRF 19. **High**: native resolution (up to 1080p), `veryfast`, CRF 18 |
| FPS | 60 | 30 fps (lighter) or 60 fps |
| Format | MP4 | MP4 (`+faststart`) or MKV |
| Export mode | Quick copy | **Quick copy**: remux the raw capture (fast). **Re-encode**: libx264 `fast` at the chosen CRF (smaller file) |
| CRF | 20 | Re-encode quality (14–32; lower = higher quality/size) |
| Output folder | `~/Videos/UNI2-Recordings` | On Windows: `%USERPROFILE%\Videos\UNI2-Recordings`. Accepts a custom path, `~/...` and a Unix path under Wine |
| Language | English | **English**, **Português (Brasil)** or **Español** — applies to the add-on UI/HUD and native messages |

Settings are stored in the mod's `ModSettings.ini`, section `[MatchRecorder]`
(`Enabled`, `Hud`, `Quality`, `Fps`, `Format`, `Encode`, `Crf`, `OutputDir`, `Language`).

### Output

- Test: `capture_test_YYYYMMDD-HHMMSS.mp4|mkv` in the output folder root.
- Series: a dedicated subfolder under `~/Videos/UNI2-Recordings/` (named after the first `.rep` of the
  series, or `UNI2_<job>` when there is no replay; collisions get `_2`, `_3`, ... suffixes) containing:
  - one single video for the series (`.mp4`/`.mkv`, same base name as the first `.rep`);
  - the individual `.rep` files of each match/rematch in the series, with their original names.
- Offline (VS Player / VS CPU): one video for the series in the same structure; if the game does not
  generate a `.rep`, the folder contains only the video.
- Orphan `MR-` replay (no video): its own folder with the `.rep` (`replay_only`).
- The `.rep` files in `UNI2-IM/Replays` remain untouched; a **copy** goes to the series folder.

---

## How it works

```
main.lua  ◄── ipc/host.json ──  MatchRecorderCore.dll  ──► recording + finalization
   │              ipc/state.json       │
   │                                   ├─ D3D9 Present hook → game backbuffer
   ▼                                   ├─ audio: Wine mmdevapi hook | Windows WASAPI process loopback
F1 / HUD / save_record                 └─ static FFmpeg 7.1.1 + libx264 (raw MKV → final MP4/MKV)
```

- **Lua** detects online match start/end (host events) and offline matches (scene/battle_mode polling),
  keeps the session continuous across rematches, saves each `.rep` with `uni2.replay.save_record`,
  draws the UI/HUD and exchanges JSON files in `ipc/`.
- **DLL** installs a chained hook on the mod's `Present` (captures before the original Present, without
  overlays), reads the D3D9 backbuffer (downscaling on the GPU when the profile asks for 720p),
  captures game audio and encodes on a worker thread. The finalization worker produces the MP4/MKV and
  copies the `.rep` files into the series folder.

More details: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/IPC.md](docs/IPC.md).

---

## Repository layout

```
MatchRecorder/
├── README.md                  this file (English, default)
├── CHANGELOG.md
├── LICENSE                    GPL-3.0
├── Makefile                   deps / build / package / release / test-tools / clean
├── addon/                     Lua add-on + manifest + logo
│   ├── addon.ini
│   ├── main.lua
│   └── ui/logo.png
├── docs/
│   ├── ARCHITECTURE.md        internals, capture, audio, encoding, recovery
│   ├── BUILD.md               how to build, test and package
│   ├── IPC.md                 state.json / host.json protocol
│   ├── pt-BR/                 Portuguese (Brazil) documentation
│   └── es/                    Spanish documentation
├── native/                    C++ DLL source (Win32 x86)
│   ├── include/AddonApi.h     UNI2-IM add-on API v7
│   └── src/
│       ├── dllmain.cpp
│       ├── controller.cpp/.h
│       ├── recorder.cpp/.h
│       ├── audio_capture.cpp/.h
│       ├── i18n.cpp/.h        native message catalog (en / pt-BR / es)
│       ├── json.cpp/.h
│       └── util.cpp/.h
├── tests/                     DLL harness, D3D9 capture harness, encode benchmark, audio probe
├── recordings/                sample match recordings (video paired with its `.rep`)
├── dist/                      add-on package + checksum (generated by `make package`, ignored by git)
└── third_party/               source manifest, licenses and `make deps` build (dist/cache/src ignored)
```

---

## Status

**Validated (Linux, GE-Proton 11-17):**

- Add-on loads and the DLL initializes (`MatchRecorderCore v1.3.0 init (api=7, wine=1)`).
- `Present` hook chained to the mod's Present; capture harness without the game
  (`tests/capture_harness.cpp`) with a fake 1920×1080 D3D9 device + DirectSound:
  - `leve` 60 fps: 360/360 frames, 0 drops, 720p H.264 + AAC 48 kHz, 6.04 s, `status=ok`, video + `.rep`
    in the series folder;
  - `equilibrado` 30 fps MKV, `leve` with Re-encode, `alto` 1080p and the `StretchRect` fallback
    (direct 1080p readback → 720p encode) tested;
  - render thread timeline (no encode) ~3.5–4.7 ms per Present in the harness (includes the fake
    device's `memcpy`); encoding runs on a separate thread at below-normal priority.
- Continuous session (rematch → `finish`) and synthetic offline flow (2 matches without `.rep` → own
  folder) tested in `tests/dll_harness.cpp`; `host_version` reports `1.3.0`.
- Localization tested end-to-end in the DLL harness with `MR_HARNESS_LANG=pt-BR` and `es` (status text,
  details, command replies, errors and `host_config` localized) and lint-checked for the Lua UI tables
  (all keys present in `en`, `pt-BR`, `es`).
- `open_folder` command, 5 s capture test and DLL shutdown/`FreeLibrary` tested.

**Pending validation in the real game:**

- Full flow in real matches: offline detection (VS Player / VS CPU), rematch/end scenes, REC icon above
  the GRD, `.rep` pairing per session and performance with the real game.
- Real Windows path (WASAPI process loopback / fallback, `SHGetFolderPathW`, `ShellExecuteW`): compiles,
  but was not executed on a real Windows machine in this environment.

Details in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md#limitations-and-notes).

---

## Troubleshooting

| Where to look | What it contains |
|---|---|
| `UNI2-IM/Logs/UNI2_IM_*.log` | Mod log; `[MatchRecorder]` lines come from Lua and the DLL |
| `UNI2-IM/Addons/MatchRecorder/work/native.log` | DLL log (capture, audio, finalization, recovery); `ERROR`/`WARN` prefixes |
| `.../ipc/host.json` | Current state, `last_error`, recent jobs, `host_config` (texts in the selected language) |
| `.../ipc/state.json` | State published by Lua (scenes, phase, events, settings) |
| `.../work/history.json` | History of the last 40 recordings (with `status`, `error`, `note`) |

- **"Native controller unavailable" in F1:** the DLL did not load or is not updating `host.json`. Check
  the mod log for `MatchRecorderCore v... init`; verify `MatchRecorderCore.dll` is in the folder (32-bit)
  and `addon.ini` has `Native = MatchRecorderCore.dll`.
- **Recording interrupted:** the raw `.mkv` in `work/*_raw.mkv` (with its `.json`) is finalized on the
  next start.
- **Replay without video:** `*_MR-*.rep` files in `UNI2-IM/Replays` without a matching video are copied
  as `replay_only` on the next start. Replays without the `MR-` tag are never touched.
- **Desktop audio on Windows:** if the note `audio from default device (not isolated per process)`
  appears, process loopback was unavailable and the default device loopback was used as fallback.
- **Wrong language:** open F1 → Settings → Language and pick English, Português (Brasil) or Español. The
  selected language is saved in `ModSettings.ini` and applied to the native DLL on the next state flush.

---

## Documentation

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — architecture, capture, audio, encoding, naming, recovery, limits.
- [docs/IPC.md](docs/IPC.md) — `state.json` / `host.json` protocol, events, commands and settings.
- [docs/BUILD.md](docs/BUILD.md) — toolchain, DLL build, tests, packaging and GitHub release.
- [Português (Brasil)](docs/pt-BR/README.md) — documentação em português.
- [Español](docs/es/README.md) — documentación en español.
- [third_party/README.md](third_party/README.md) — how the static FFmpeg/x264 libraries are built
  and licensed ([SOURCES.md](third_party/SOURCES.md) has pins, checksums and GPL details).
- [tests/README.md](tests/README.md) — test harnesses and tools.

---

## License

This project is distributed under **GPL-3.0** (see [LICENSE](LICENSE)), because of the static linking
with FFmpeg (built with `--enable-gpl` and `--enable-libx264`) and x264 (GPLv2+). Third-party license
texts are in `third_party/licenses/`. `native/include/AddonApi.h` is the public add-on API of UNI2
Improvement Mod.
