# Build, tests and release

## Overview

`MatchRecorderCore.dll` is a static **Win32 x86 (PE32)** binary, compiled on Linux with llvm-mingw
i686. It embeds FFmpeg 7.1.1 and x264; the static libraries are built from pinned upstream sources
into `third_party/dist` with `make deps` (or restored from the prebuilt release asset). The Lua
add-on and logo are copied unchanged.

```
native/src/*.cpp + native/include/AddonApi.h + static FFmpeg/x264 (third_party/dist)
        │  llvm-mingw i686 (C++17)
        ▼
build/MatchRecorderCore.dll  (exports UNI2_AddonInit / UNI2_AddonShutdown)
        │  make package
        ▼
dist/MatchRecorder-<version>.zip
  └── MatchRecorder/{addon.ini, main.lua, ui/logo.png, MatchRecorderCore.dll}
```

`make package` compiles the DLL and writes the release zip and its `.sha256` checksum to `dist/`.
Installing into `UNI2-IM/Addons/MatchRecorder/` is a separate step: extract the zip or copy the four
runtime files yourself (or use your mod manager).

## Prerequisites

- Linux x86_64 (tested on Ubuntu 22.04) with `make`, `bash`, `python3` (zip assembly), `curl`, `tar`,
  `xz` and `sha256sum`.
- **llvm-mingw i686** — tested with `llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64` (binaries
  `i686-w64-mingw32-clang++`, `i686-w64-mingw32-gcc`, `i686-w64-mingw32-ar`,
  `i686-w64-mingw32-ranlib` and `i686-w64-mingw32-objdump`). The Makefile looks for it by default at
  `$HOME/build-uni2-mr/toolchain/llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64/bin`; override with
  `TC=/path/to/bin`.
- **NASM 2.16.03** for the x264/FFmpeg assembly sources. The Makefile uses `nasm` from `PATH` if
  present and otherwise falls back to `$HOME/build-uni2-mr/nasm/nasm`; override with
  `NASM=/path/to/nasm`.
- `native/include/AddonApi.h` (add-on API v7) is included in the repository.

The static FFmpeg/x264 libraries are not stored in git. `make deps` downloads the pinned source
tarballs, verifies their SHA-256 checksums and builds them into `third_party/dist` (details in
[../third_party/README.md](../third_party/README.md)). Alternatively, download
`MatchRecorder-<version>-win32-deps.zip` from GitHub Releases and extract it at the repository root;
it populates `third_party/dist` with the same headers and libraries.

## Third-party libraries

```bash
make deps
```

This builds x264 (commit `c24e06c2e184345ceb33eb20a15d1024d9fd3497`) and FFmpeg 7.1.1 as minimal
static i686 libraries with the neutral prefix `/opt/uni2-mr`:

- FFmpeg libraries: `libavformat`, `libavcodec`, `libavutil`, `libswscale`, `libswresample`;
- FFmpeg components: H.264 decoder/parser, AAC and libx264 encoders, MP4/Matroska muxers,
  Matroska/MOV demuxers, `file` protocol (`--enable-gpl --enable-libx264`, no network, avdevice,
  avfilter or postproc);
- x264 static library without CLI, OpenCL, lavf, ffms, gpac, swscale, avs or interlaced support;
- installed output: `third_party/dist/include/` and six `.a` files in `third_party/dist/lib/`.

Only the six libraries linked by the DLL are built and kept. Exact versions, URLs, checksums and GPL
compliance notes are in [../third_party/SOURCES.md](../third_party/SOURCES.md).

## Building the DLL

```bash
make deps        # once: builds third_party/dist
make build
```

Root Makefile targets:

| Target | Description |
|---|---|
| `make check-env` | Validates `Version` in `addon/addon.ini`, the compiler and the static libraries |
| `make deps` | Downloads (SHA-256 verified) and builds FFmpeg 7.1.1 + x264 into `third_party/dist` |
| `make build` (or `make`) | Compiles `build/MatchRecorderCore.dll` |
| `make package` | Builds the DLL and creates `dist/MatchRecorder-<version>.zip` + `.sha256` |
| `make release-deps` | Creates `dist/MatchRecorder-<version>-win32-deps.zip` + `.sha256` (libraries + licenses) |
| `make release` | Creates all release assets in `dist/`: add-on zip, deps zip and the two source tarballs |
| `make test-tools` | Compiles the standalone test harnesses into `tests/*.exe` |
| `make clean` | Removes `build/`, `dist/`, `tests/*.exe`, `tests/harness_work/`, `tests/capture_work/` |
| `make distclean` | `clean` plus `third_party/dist/`, `third_party/cache/` and `third_party/src/` |

Optional variables:

| Variable | Default | Description |
|---|---|---|
| `TC` | `$HOME/build-uni2-mr/toolchain/llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64/bin` | llvm-mingw i686 `bin/` directory |
| `NASM` | `nasm` in `PATH`, else `$HOME/build-uni2-mr/nasm/nasm` | NASM executable |
| `JOBS` | `nproc` | Parallel jobs for `make deps` |
| `FFMPEG_DIST` | `third_party/dist` | Install prefix for `include/` and `lib/` (static FFmpeg/x264) |
| `DEPS_CACHE` | `third_party/cache` | Cache for the verified source tarballs |
| `DEPS_PREFIX` | `/opt/uni2-mr` | Configure prefix embedded in the static libraries |
| `BUILD_DIR` | `build` | Output/build directory |
| `DIST_DIR` | `dist` | Release asset directory |
| `VERSION` | read from `addon/addon.ini` | Override the package version (`x.y.z`) |

The Makefile compiles, with `-std=c++17 -O2 -Wall -Wno-unused-function`:

`json.cpp`, `util.cpp`, `i18n.cpp`, `audio_capture.cpp`, `recorder.cpp`, `controller.cpp`,
`dllmain.cpp`.

And links:

```bash
i686-w64-mingw32-clang++ -shared -static -o build/MatchRecorderCore.dll \
  build/obj/*.o -Wl,--kill-at \
  -Lthird_party/dist/lib -lavformat -lavcodec -lswresample -lswscale -lavutil -lx264 \
  -lbcrypt -lole32 -lshell32
```

Check the exports:

```bash
i686-w64-mingw32-objdump -p build/MatchRecorderCore.dll | sed -n '/Export Table/,/Import Table/p'
# 1  0x...  UNI2_AddonInit
# 2  0x...  UNI2_AddonShutdown
```

### Build notes

- `-Wl,--kill-at` removes the `@N` decoration from `__stdcall` exports, which is what UNI2-IM looks
  for (`UNI2_AddonInit`, `UNI2_AddonShutdown`).
- `dllmain.cpp` includes API v7 (`native/include/AddonApi.h`) and uses only Win32 + D3D9.
- The DLL imports only system DLLs (`bcrypt`, `KERNEL32`, `msvcrt`, `ole32`, `SHELL32`); FFmpeg and
  x264 are statically linked and network support is not compiled in.
- Warnings known to be harmless: `delete` on a class with non-virtual destructor in
  `audio_capture.cpp`, unused fields in `recorder.h`, and `&&`/`||` precedence in `util.cpp`.
- The native message catalog is `native/src/i18n.cpp` (generated/maintained table with `en`, `pt-BR`
  and `es` columns). When adding a new native message, add the key to the catalog and use `Tr`/`Trf`.

### Rebuilding on Windows

The code is C++17 + Win32/D3D9 and uses no Linux-only APIs. To produce the DLL on Windows:

1. Install an **i686 MinGW/LLVM-MinGW** toolchain (32-bit, e.g. MSYS2 `mingw-w64-i686-gcc` or
   llvm-mingw i686).
2. Obtain the static i686 libraries: extract `MatchRecorder-<version>-win32-deps.zip` from the
   release at the repository root (provides `third_party/dist/include` and `third_party/dist/lib`),
   or rebuild FFmpeg/x264 for the same ABI as described in
   [../third_party/README.md](../third_party/README.md).
3. Compile the same `native/src/*.cpp` with
   `-std=c++17 -O2 -Inative/include -Ithird_party/dist/include` and link as a DLL with the same
   libraries (`-Wl,--kill-at` on lld/MinGW).

At runtime on Windows, the DLL only depends on the system DLLs above and the game.

## Installing into the add-on (manual)

`make package` writes the release zip to `dist/`; copy or extract its contents into the mod folder:

- `build/MatchRecorderCore.dll` → `UNI2-IM/Addons/MatchRecorder/MatchRecorderCore.dll`
- `addon/main.lua` → `UNI2-IM/Addons/MatchRecorder/main.lua`
- `addon/addon.ini` → `UNI2-IM/Addons/MatchRecorder/addon.ini`
- `addon/ui/logo.png` → `UNI2-IM/Addons/MatchRecorder/ui/logo.png`

Or simply extract `dist/MatchRecorder-<version>.zip` into `UNI2-IM/Addons/` (the zip already contains
the `MatchRecorder/` folder). On the default Steam Linux install, that directory is:
`$HOME/.local/share/Steam/steamapps/common/UNDER NIGHT IN-BIRTH II Sys Celes/UNI2-IM/Addons/`.

`ipc/` and `work/` are created at runtime.

## Tests

Details in [../tests/README.md](../tests/README.md). Summary:

```bash
make deps
make build
make test-tools   # builds tests/*.exe with the same toolchain

# DLL harness (no game needed; fake host + IPC)
cd tests
rm -rf harness_work
TC="$HOME/build-uni2-mr/toolchain/llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64/bin"
WINE="$HOME/.local/share/Steam/compatibilitytools.d/GE-Proton11-17-x86_64/files/bin/wine"
PFX="$HOME/.local/share/Steam/steamapps/compatdata/2076010/pfx"
WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./dll_harness.exe

# Optional: exercise native localization
MR_HARNESS_LANG=pt-BR WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./dll_harness.exe
```

The harness creates `tests/harness_work/` (safe to delete afterwards). `capture_harness.cpp` (fake
D3D9 + DirectSound) tests real capture and creates `tests/capture_work/`; commands are in
[../tests/README.md](../tests/README.md).

Lua syntax check (optional, if `luacheck` is available):

```bash
luacheck addon/main.lua
```

## Packaging and GitHub Releases

The automated GitHub Actions workflow builds the native DLL, creates the add-on package, validates the Win32 x86 architecture and required exports, checks the package checksum, and publishes **only**:

- `MatchRecorder-<version>.zip` — the complete installable add-on (Lua files, logo, manifest and DLL).
- `MatchRecorder-<version>.zip.sha256` — package checksum.

The workflow runs `make deps` to compile the pinned FFmpeg/x264 static libraries required by the DLL, then runs `make package`. Those libraries are linked into `MatchRecorderCore.dll`; no separate FFmpeg executable, dependency ZIP or FFmpeg/x264 source archive is attached to the GitHub Release.

For a local build, use:

```bash
make deps
make package
```

This creates the same two package files in `dist/`. The Makefile still contains the optional `make release-deps` and `make release` developer targets for assembling dependency/source bundles locally; **they are not used by the automated GitHub Release workflow**.

The DLL statically links GPL-enabled FFmpeg and x264. Publishing only the installable ZIP does not remove applicable source-code obligations. The pinned source URLs, checksums, versions, build recipe and license texts remain documented in [../third_party/SOURCES.md](../third_party/SOURCES.md). The release package is not a standalone FFmpeg distribution.

The normal release is published by running the workflow from [GitHub Actions](https://github.com/mistowest/Uni2-MatchRecorder-Addon/actions/workflows/release.yml) or pushing a version tag matching `addon/addon.ini`. The workflow derives the release tag from that version and rejects a mismatched pushed tag.

`dist/MatchRecorder-<version>.zip` contains the `MatchRecorder/` folder with `addon.ini`, `main.lua`, `ui/logo.png` and `MatchRecorderCore.dll` (no `ipc/` or `work/`). The version is read from `addon/addon.ini` and checked against `kNativeVersion` in `native/src/util.h` and `VERSION` in `addon/main.lua`. Extract the ZIP into the UNI2-IM add-ons folder to install.

## Generated files

Ignored by git:

- `build/` — objects, compiled DLL and temporary packaging directories.
- `dist/` — release zips/checksums and source tarballs (`make package`, `make release`).
- `third_party/dist/` — libraries and headers built by `make deps` (or extracted from the deps asset).
- `third_party/cache/` — verified upstream source tarballs.
- `third_party/src/` — temporary build tree and logs while `make deps` runs.
- `tests/harness_work/` — temporary directory of `dll_harness`.
- `tests/capture_work/` — temporary directory of `capture_harness` (fake D3D9 + DirectSound).
- `*.exe`, `*.o` — test binaries/objects.
