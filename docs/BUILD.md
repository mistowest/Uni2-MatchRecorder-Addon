# Build, tests and release

## Overview

`MatchRecorderCore.dll` is a **Win32 x86 (PE32)** binary built from the Rust
workspace at the repository root and linked against static FFmpeg 7.1.1 and x264 libraries.
The static libraries are built from pinned upstream sources into
`third_party/dist` with `make deps`. The GitHub Release does not provide a
separate dependency asset. The Lua add-on and logo are copied unchanged.

```
src/*.rs (match-recorder-core) + native/src/*.rs (match-recorder-native)
        + static FFmpeg/x264 (third_party/dist) + Win32/D3D9 FFI
        │  rustc / cargo (i686-pc-windows-gnu, GNU linker)
        ▼
build/MatchRecorderCore.dll  (exports UNI2_AddonInit / UNI2_AddonShutdown)
        │  make package
        ▼
dist/MatchRecorder-<version>.zip
  └── MatchRecorder/{addon.ini, main.lua, ui/logo.png, MatchRecorderCore.dll}
```

`make build` compiles `target/i686-pc-windows-gnu/release/match_recorder_native.dll`
and installs it as `build/MatchRecorderCore.dll`. `make package` builds the DLL
and writes the release zip and its `.sha256` checksum to `dist/`. Installing
into `UNI2-IM/Addons/MatchRecorder/` is a separate step: extract the zip or copy
the four runtime files yourself (or use your mod manager).

## Prerequisites

- Linux x86_64 (tested on Ubuntu 22.04) with `make`, `bash`, `python3` (zip
  assembly), `curl`, `tar`, `xz` and `sha256sum`.
- **Rust stable (>= 1.80)** with the **`i686-pc-windows-gnu`** target
  (`rustup target add i686-pc-windows-gnu`) and Cargo.
- **GNU MinGW-w64 i686 toolchain** — on Debian/Ubuntu
  `gcc-mingw-w64-i686` and `binutils-mingw-w64-i686` provide
  `i686-w64-mingw32-gcc`, `i686-w64-mingw32-ar`, `i686-w64-mingw32-ranlib` and
  `i686-w64-mingw32-objdump`. The **same** toolchain builds the pinned
  FFmpeg/x264 libraries and links the Rust DLL. Do not mix it with llvm-mingw:
  the Makefile rejects LLVM/Clang and mixed dependency/linker toolchains instead
  of failing later with missing `libgcc` or `ftime32` symbols.
- **NASM** (`nasm` package; 2.16.03 tested) for the x264/FFmpeg assembly
  sources. Install it in `PATH` or pass `NASM=/path/to/nasm`.
- The UNI2-IM Addon API v7 ABI is mirrored in `native/src/abi.rs`.

The static FFmpeg/x264 libraries are not stored in git. `make deps` downloads
the pinned source tarballs, verifies their SHA-256 checksums and builds them
into `third_party/dist` (details in
[../third_party/README.md](../third_party/README.md)). There is no prebuilt
dependency ZIP in GitHub Releases.

The Makefile detects `i686-w64-mingw32-gcc` from `PATH` (falling back to
`/usr/bin`), passes that compiler explicitly to Cargo as the Rust linker, and
records the compiler version, pinned source versions and build configuration in
`third_party/dist/.matchrecorder-deps`. `make deps` rebuilds when the recorded
compiler no longer matches, and `make build` refuses a dependency directory
built by another toolchain or without a manifest.

## Third-party libraries

```bash
make deps
```

This builds x264 (commit `c24e06c2e184345ceb33eb20a15d1024d9fd3497`) and
FFmpeg 7.1.1 as minimal static i686 libraries with the neutral prefix
`/opt/uni2-mr`:

- FFmpeg libraries: `libavformat`, `libavcodec`, `libavutil`, `libswscale`,
  `libswresample`;
- FFmpeg components: H.264 decoder/parser, AAC and libx264 encoders, MP4/Matroska
  muxers, Matroska/MOV demuxers, `file` protocol (`--enable-gpl
  --enable-libx264`, no network, avdevice, avfilter or postproc);
- x264 static library without CLI, OpenCL, lavf, ffms, gpac, swscale, avs or
  interlaced support;
- installed output: `third_party/dist/include/` and six `.a` files in
  `third_party/dist/lib/`.

Only the six libraries linked by the DLL are built and kept. Exact versions,
URLs, checksums and GPL compliance notes are in
[../third_party/SOURCES.md](../third_party/SOURCES.md).

## Building the DLL

```bash
make deps        # once: builds third_party/dist
make build
```

Root Makefile targets:

| Target | Description |
|---|---|
| `make check-env` | Validates `Version` in `addon/addon.ini` and `NATIVE_VERSION` in `src/platform.rs`, and checks the static libraries |
| `make check-rust` | Checks that Cargo and the Rust target are installed |
| `make deps` | Downloads (SHA-256 verified) and builds FFmpeg 7.1.1 + x264 into `third_party/dist` |
| `make build` (or `make`) | Builds the Rust DLL into `target/` and copies it to `build/MatchRecorderCore.dll` |
| `make package` | Builds the DLL and creates `dist/MatchRecorder-<version>.zip` + `.sha256` |
| `make release-deps` | Legacy local target: creates a dependency ZIP + checksum; not used by GitHub Actions |
| `make release` | Legacy local bundle target: creates the add-on, dependency and source archives; not used by GitHub Actions |
| `make clean` | Removes `build/`, `dist/` and the Cargo `target/` directory |
| `make distclean` | `clean` plus `third_party/dist/`, `third_party/cache/` and `third_party/src/` |

Optional variables:

| Variable | Default | Description |
|---|---|---|
| `TC` | directory of `i686-w64-mingw32-gcc` in `PATH`, else `/usr/bin` | GNU MinGW-w64 i686 `bin/` directory used for both `make deps` and the Rust link |
| `NASM` | `nasm` in `PATH` | NASM executable |
| `JOBS` | `nproc` | Parallel jobs for `make deps` |
| `FFMPEG_DIST` | `third_party/dist` | Install prefix for `include/` and `lib/` (static FFmpeg/x264) |
| `DEPS_CACHE` | `third_party/cache` | Cache for the verified source tarballs |
| `DEPS_PREFIX` | `/opt/uni2-mr` | Configure prefix embedded in the static libraries |
| `CARGO` | `cargo` | Cargo executable |
| `RUST_TARGET` | `i686-pc-windows-gnu` | Rust target triple for the DLL |
| `CARGO_TARGET_DIR` | `target` | Cargo build directory |
| `RUST_LINKER` | `$(TC)/i686-w64-mingw32-gcc` | Rust Windows GNU linker; must match the toolchain that built `third_party/dist` (normally leave unset) |
| `BUILD_DIR` | `build` | Output/build directory |
| `DIST_DIR` | `dist` | Release asset directory |
| `VERSION` | read from `addon/addon.ini` | Override the package version (`x.y.z`) |

The Makefile invokes:

```bash
FFMPEG_DIST="$PWD/third_party/dist" \
  CARGO_TARGET_I686_PC_WINDOWS_GNU_LINKER="$TC/i686-w64-mingw32-gcc" \
  cargo build --locked -p match-recorder-native \
  --target i686-pc-windows-gnu --release
```

`native/build.rs` locates the static libraries under `FFMPEG_DIST` (default
`third_party/dist`), requires the `.matchrecorder-deps` manifest to match the
pinned versions/configuration, prints the link search path and links:

```
avformat avcodec swresample swscale avutil x264 bcrypt ole32 shell32
```

It also passes `-Wl,--kill-at` for the Windows GNU target so the `extern
"system"` exports are undecorated. When no FFmpeg libraries are present at all
(for example in the Rust CI check), the build still succeeds without the
`ffmpeg` cfg and uses the honest `UnavailableMediaBackend` fallback. A partial
or unmanifested library directory is rejected instead of being linked by
accident.

Check the exports:

```bash
i686-w64-mingw32-objdump -p build/MatchRecorderCore.dll | sed -n '/Export Table/,/Import Table/p'
# 1  0x...  UNI2_AddonInit
# 2  0x...  UNI2_AddonShutdown
```

### Build notes

- `-Wl,--kill-at` removes the `@N` decoration from `__stdcall` exports, which is
  what UNI2-IM looks for (`UNI2_AddonInit`, `UNI2_AddonShutdown`).
- `native/src/abi.rs` mirrors UNI2-IM Addon API v7 with the same pointer
  layout as the host-provided callback table.
- The media backend uses hand-written Win32, D3D9, WASAPI and FFmpeg FFI. Every
  FFmpeg struct layout has compile-time size/offset assertions for the i686
  ABI; the FFmpeg build configuration is pinned by `make deps`.
- The DLL imports only system DLLs (`KERNEL32`, `msvcrt`, `ole32`, `SHELL32`,
  `USER32`, `USERENV`, `WS2_32`, `bcrypt`, `NTDLL`, plus Windows API-set
  forwarding); FFmpeg and x264 are statically linked and network support is not
  compiled in.
- The native message catalog lives in `src/i18n.rs` (`en`, `pt-BR`, `es`).
  When adding a new native message, add the key to the catalog and use the
  controller's localization helpers.

### Rebuilding on Windows

The source is Rust (edition 2021, MSRV 1.80) with Win32/D3D9 FFI and has no
Linux-only APIs. To produce the DLL on Windows:

1. Install a Rust toolchain with the **i686-pc-windows-gnu** target and a 32-bit
   MinGW-w64 GNU linker/toolchain (for example MSYS2 `mingw-w64-i686-gcc`).
2. Build the static i686 FFmpeg/x264 libraries according to
   [../third_party/README.md](../third_party/README.md), or set `FFMPEG_DIST` to
   an existing install prefix.
3. Run `cargo build --locked -p match-recorder-native --target
   i686-pc-windows-gnu --release` and copy
   `target/i686-pc-windows-gnu/release/match_recorder_native.dll` to
   `MatchRecorderCore.dll`.

At runtime on Windows, the DLL only depends on the system DLLs above and the
game.

## Installing into the add-on (manual)

`make package` writes the release zip to `dist/`; copy or extract its contents
into the mod folder:

- `build/MatchRecorderCore.dll` → `UNI2-IM/Addons/MatchRecorder/MatchRecorderCore.dll`
- `addon/main.lua` → `UNI2-IM/Addons/MatchRecorder/main.lua`
- `addon/addon.ini` → `UNI2-IM/Addons/MatchRecorder/addon.ini`
- `addon/ui/logo.png` → `UNI2-IM/Addons/MatchRecorder/ui/logo.png`

Or simply extract `dist/MatchRecorder-<version>.zip` into `UNI2-IM/Addons/` (the
zip already contains the `MatchRecorder/` folder). On the default Steam Linux
install, that directory is:
`$HOME/.local/share/Steam/steamapps/common/UNDER NIGHT IN-BIRTH II Sys Celes/UNI2-IM/Addons/`.

`ipc/` and `work/` are created at runtime.

## Tests

Run from the repository root:

```bash
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

The workspace tests cover the platform-independent controller contract
(protocol v1 parsing/encoding, session/job state, history, localization,
settings, commands, recovery and finalization behavior) and native adapter
details (ABI layout, IPC/platform helpers, logging, fallback backend). The
Rust CI workflow also runs:

```bash
cargo check -p match-recorder-native --target i686-pc-windows-gnu
# after installing the MinGW GNU linker:
cargo build -p match-recorder-native --target i686-pc-windows-gnu --release
```

and verifies the generated PE32 i386 DLL exports. With FFmpeg libraries
available, pass `FFMPEG_DIST=/path/to/dist` to enable the real media backend in
the Windows build.

## Packaging and GitHub Releases

The automated GitHub Actions workflow builds the native DLL, creates the add-on
package, validates the Win32 x86 architecture and required exports, checks the
package checksum, and publishes **only**:

- `MatchRecorder-<version>.zip` — the complete installable add-on (Lua files, logo, manifest and DLL).
- `MatchRecorder-<version>.zip.sha256` — package checksum.

The workflow installs the GNU MinGW-w64 i686 toolchain and NASM, runs
`make deps` to compile the pinned FFmpeg/x264 static libraries required by the
DLL, then runs `make package` with the same GNU MinGW linker to build
`MatchRecorderCore.dll`. Those libraries are linked into
the DLL; no separate FFmpeg executable, dependency ZIP or FFmpeg/x264 source
archive is attached to the GitHub Release.

For a local build, use:

```bash
make deps
make package
```

This creates the same two package files in `dist/`. The Makefile still contains
the optional `make release-deps` and `make release` developer targets for
assembling dependency/source bundles locally; **they are not used by the
automated GitHub Release workflow**.

The DLL statically links GPL-enabled FFmpeg and x264. Publishing only the
installable ZIP does not remove applicable source-code obligations. The pinned
source URLs, checksums, versions, build recipe and license texts remain
documented in [../third_party/SOURCES.md](../third_party/SOURCES.md). The
release package is not a standalone FFmpeg distribution.

The normal release is published by running the workflow from
[GitHub Actions](https://github.com/mistowest/Uni2-MatchRecorder-Addon/actions/workflows/release.yml)
or pushing a version tag matching `addon/addon.ini`. The workflow derives the
release tag from that version and rejects a mismatched pushed tag.

`dist/MatchRecorder-<version>.zip` contains the `MatchRecorder/` folder with
`addon.ini`, `main.lua`, `ui/logo.png` and `MatchRecorderCore.dll` (no `ipc/` or
`work/`). The version is read from `addon/addon.ini` and checked against
`NATIVE_VERSION` in `src/platform.rs` and `VERSION` in `addon/main.lua`.
Extract the ZIP into the UNI2-IM add-ons folder to install.

## Generated files

Ignored by git:

- `build/` — compiled DLL copy and temporary packaging directories.
- `dist/` — add-on ZIP and checksum generated by `make package` (the optional local `make release` target also creates additional bundles).
- `target/` — Cargo build output and incremental artifacts.
- `third_party/dist/` — libraries and headers built locally by `make deps`.
- `third_party/cache/` — verified upstream source tarballs.
- `third_party/src/` — temporary build tree and logs while `make deps` runs.
- `*.dll`, `*.pdb`, `*.o`, `*.obj`, `*.exe` — local build artifacts.
