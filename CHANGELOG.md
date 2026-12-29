# Changelog

Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Changed

- Native core rewritten in Rust with no C++ code left in the repository:
  - `match-recorder-core` (root `src/`) owns the platform-independent controller, protocol v1,
    history, jobs, session, localization, logging and media boundary;
  - `match-recorder-native` (`native/`, Win32 x86) owns the UNI2-IM Addon API v7 exports, IPC
    worker, logging glue and the D3D9/WASAPI/Wine/FFmpeg media backend behind `cfg(ffmpeg)`;
  - when FFmpeg static libraries are absent, the Windows crate still compiles against the honest
    `UnavailableMediaBackend` (CI path); `make deps` + `make build`/`make package` link the pinned
    FFmpeg/x264 static libraries into `MatchRecorderCore.dll`;
  - bootstrapped C++ sources, `native/include/AddonApi.h` and the C++ test harnesses were removed;
    the ABI is mirrored in `native/src/abi.rs`;
  - `Makefile` and GitHub workflows build the Rust workspace (Rust >= 1.80, `i686-pc-windows-gnu`,
    GNU MinGW linker) and validate `NATIVE_VERSION` in `src/platform.rs`;
  - one GNU MinGW-w64 i686 toolchain now builds the pinned FFmpeg/x264 libraries and links the Rust
    DLL; the Makefile passes that linker to Cargo automatically, rejects LLVM-MinGW and mismatched
    linkers, records versions/configuration/compiler in `third_party/dist/.matchrecorder-deps`, and
    `native/build.rs` rejects partial or unmanifested static libraries; the release workflow no
    longer installs llvm-mingw;
  - documentation updated for the Rust-only layout and workflow.

## [1.3.0] — 2026-12-28

### Added

- **Localization (i18n)** for the add-on and the native controller, with **English as the default
  language** and **Português (Brasil)** plus **Español**:
  - new **Language** selector in F1 → Settings (English / Português (Brasil) / Español), stored as
    `Language` in `[MatchRecorder]` (`ModSettings.ini`) and sent to the DLL in `settings.language`;
  - Lua UI, HUD, toasts, status and history texts localized through the `I18N` tables in
    `addon/main.lua`;
  - native DLL messages (status, details, command replies, notes, errors, `last_error`, job history
    and `host_config`) moved to a message catalog in `native/src/i18n.cpp` (`Tr` / `Trf`), selected at
    runtime by the `language` setting;
  - logs and diagnostic messages from the native layer normalized to English (`ERROR` / `WARN`),
    matching the default language;
  - documentation reorganized into English (default) plus `docs/pt-BR/` and `docs/es/`.
- Root `Makefile` with `deps`, `build`, `package`, `release-deps`, `release`, `test-tools`, `clean`,
  `distclean`, `check-env` and `check-deps` targets.
- Reproducible third-party build: `make deps` downloads the pinned FFmpeg 7.1.1 and x264 sources
  (SHA-256 verified), builds minimal static Win32 x86 libraries (`libavformat`, `libavcodec`,
  `libswresample`, `libswscale`, `libavutil`, `libx264`) and installs them into `third_party/dist`.
  The compiled `.a` files are no longer tracked in git; they are built locally by `make deps` and
  are not published as a separate GitHub Release asset.
- The legacy local `make release` target can assemble dependency/source bundles in `dist/`; the
  automated GitHub Actions release workflow uses `make package` and publishes only the add-on ZIP
  and its `.sha256` checksum. Source-code obligations are documented in `third_party/SOURCES.md`.
- `tests/dll_harness.cpp`: optional `MR_HARNESS_LANG` environment variable to exercise the native
  localization (e.g. `MR_HARNESS_LANG=pt-BR`).

### Changed

- Repository reorganized for clarity: sources under `addon/`, `native/`, `tests/`, `docs/` (with
  `docs/pt-BR/` and `docs/es/`), and tooling in a single root `Makefile`; old `lua/`, `ui/`, `test/`
  and `legacy-host/` directories were removed.
- `make package` builds and assembles `dist/MatchRecorder-<version>.zip` and its `.sha256` checksum;
  install by extracting the zip into `UNI2-IM/Addons/`.
- DLL link line reduced to the static FFmpeg/x264 libraries and the three system imports
  (`bcrypt`, `ole32`, `shell32`); the DLL imports only `bcrypt.dll`, `KERNEL32.dll`, `msvcrt.dll`,
  `ole32.dll` and `SHELL32.dll`.
- `third_party/` restructured: only `README.md`, `SOURCES.md` and `licenses/` are tracked; the
  generated `dist/`, `cache/` and `src/` directories are ignored.
- Test job IDs renamed to `test-YYYYMMDD-HHMMSS` and test output files to
  `capture_test_YYYYMMDD-HHMMSS`, matching the English default.
- Version bumped to **1.3.0** (`addon.ini`, `kNativeVersion`, `main.lua`, docs).

### Removed

- Legacy shell scripts (build, install and package), replaced by the root `Makefile`.
- Legacy Python/ffmpeg host directory.
- Vended `third_party/dist` binaries and headers (including unused FFmpeg libraries) from Git.

## [1.2.0] — 2026-12-28

### Added

- Automatic recording of **offline** matches (VS Player / VS CPU), detected by scene polling and
  `battle_mode` in Lua; training, replay and spectating remain ignored.
- Continuous session per series: one video per series; rematches stay in the same video and each
  match/rematch has its `.rep` attached to the same folder. Recording only ends when the series ends
  (return to lobby/menu, offline end without rematch, `finish`/`shutdown` or time limit).
- Separate folders per series under `~/Videos/UNI2-Recordings/<series>/` with the single video and all
  `.rep` files of the series (original names preserved); orphan `MR-` replay gets its own folder.
- Performance profiles: **Light** (`leve`, default: 720p, x264 `superfast`, CRF 20, 1 thread),
  **Balanced** (`equilibrado`: 720p, `veryfast`, CRF 19) and **High** (`alto`: native resolution,
  `veryfast`, CRF 18); FPS 30 or 60.
- **Show REC icon on HUD** option (on by default) in F1.

### Changed

- Lighter capture: staging surface pool, 720p GPU downscale via `StretchRect` with automatic fallback
  to direct readback, `LockRect` + `sws_scale` moved to the encode thread (below normal priority),
  1-thread encode and `tune=zerolatency`; the render thread only queues the frame.
- REC badge is now fixed and centered above the GRD (`x=558, y=606` in logical 1280×720); `HudPos`
  removed.
- `TailSec` removed from the protocol and UI (a series only ends with a `finish` event).
- IPC protocol: new `finish`/`abort` events, `offline`/`match_index` fields and `quality`/`fps`
  settings; `state.json` written only when it changes + heartbeat (~1 s), `host.json` read every
  ~500 ms and by the DLL only when `state.json` size/mtime change (stamp saved after valid JSON).
- New Settings UI with quality profiles, FPS and online/offline session state.

### Tests

- `tests/capture_harness.cpp`: fake 1920×1080 D3D9 device + DirectSound validating real capture
  (profiles, formats, re-encode, readback fallbacks and audio).
- `tests/dll_harness.cpp`: covers online session with rematch, offline session with 2 matches and
  per-series folders.

## [1.1.0] — 2026-12-28

### Added

- Native DLL `MatchRecorderCore.dll` (Win32 x86) with capture, audio, encode and finalization inside
  the game (static FFmpeg 7.1.1 + libx264 embedded), replacing the Python/ffmpeg host.
- Video capture through a chained `IDirect3DDevice9::Present` hook (D3D9 backbuffer, up to 1080p60).
- Game audio only:
  - Wine/Proton: hook on Wine's `mmdevapi.dll` (`IAudioRenderClient` vtable).
  - Windows: WASAPI process loopback of the game process, with fallback to device loopback.
- MP4 (`+faststart`) / MKV export, Quick copy and Re-encode modes (libx264, CRF 14–32).
- Automatic video + `.rep` pairing (copy of the replay saved with tag `MR-<job>`), without changing
  original replays.
- History (`work/history.json`, 40 entries), recovery of interrupted raw captures and `replay_only`
  import of unpaired `MR-` replays.
- 5 s capture test and "Open folder" command in F1.
- New logo (`ui/logo.png`).

### Changed

- Lua add-on updated for IPC protocol v1 with the native controller (UI texts adjusted, no references
  to the Python/VAAPI host).
- Project reorganized and documented in `README.md`, `docs/` and `third_party/README.md`.

## [1.0.0] — earlier

- Initial version: Lua add-on + Python controller (`x11grab` + VAAPI/ffmpeg + audio sink).
