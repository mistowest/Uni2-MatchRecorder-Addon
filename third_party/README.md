# Native dependencies (FFmpeg + x264)

`MatchRecorderCore.dll` statically links FFmpeg 7.1.1 and x264 for all video/audio encoding and
muxing (libavformat, libavcodec, libswresample, libswscale, libavutil and libx264). There is no
runtime dependency on `ffmpeg.exe` or the `ffmpeg` CLI: encoding runs inside the game process.

The compiled libraries are not tracked in git. They are generated into `third_party/dist/` by
`make deps` from the pinned upstream archives, or restored from the prebuilt
`MatchRecorder-<version>-win32-deps.zip` release asset.

## Folder layout

| Path | Status | Contents |
|---|---|---|
| `SOURCES.md` | tracked | Pinned versions, upstream URLs, SHA-256 checksums, build configuration and GPL source offer |
| `licenses/` | tracked | FFmpeg (`COPYING.GPLv2`, `COPYING.GPLv3`, `COPYING.LGPLv2.1`, `COPYING.LGPLv3`) and x264 (`x264-COPYING`) license texts |
| `dist/` | generated, ignored | `include/` and `lib/` with the six static libraries used by the DLL |
| `cache/` | generated, ignored | Checksum-verified upstream source tarballs (`ffmpeg-7.1.1.tar.xz`, `x264-<commit>.tar.gz`) |
| `src/` | temporary, ignored | Extracted sources, staging prefix and build logs while `make deps` runs (removed on success) |

## Building the libraries

Requirements: Linux x86_64 with `make`, `bash`, `curl`, `tar`, `xz`, `sha256sum`, NASM and the
llvm-mingw i686 toolchain (see [../docs/BUILD.md](../docs/BUILD.md)).

```bash
make deps
```

This downloads and verifies the two source tarballs, configures and compiles x264 and FFmpeg, and
installs only the headers and libraries listed below into `third_party/dist/`. Build logs are kept
under `third_party/src/logs/` if a step fails.

Relevant Makefile variables: `TC` (llvm-mingw `bin/`), `NASM`, `JOBS` (parallel jobs),
`FFMPEG_DIST` (install prefix, default `third_party/dist`), `DEPS_CACHE` (source cache, default
`third_party/cache`) and `DEPS_PREFIX` (configure prefix embedded in the libraries, default
`/opt/uni2-mr`).

### Using the prebuilt release asset

Download `MatchRecorder-<version>-win32-deps.zip` from the GitHub release and extract it at the
repository root. It populates `third_party/dist/{include,lib}` and includes `licenses/`,
`SOURCES.md` and this README. `make build` and `make package` can then run without rebuilding the
libraries. `make release-deps` creates that zip from a local `make deps` build, and `make release`
also copies the two source tarballs to `dist/`.

`make distclean` removes `third_party/dist`, `third_party/cache` and `third_party/src`.

## What gets installed

- `dist/include/`: `libavcodec/`, `libavformat/`, `libavutil/`, `libswscale/`,
  `libswresample/`, `x264.h`, `x264_config.h`
- `dist/lib/`: `libavformat.a`, `libavcodec.a`, `libswresample.a`, `libswscale.a`, `libavutil.a`,
  `libx264.a`

Only these libraries are built and installed. `libavdevice`, `libavfilter` and `libpostproc` are
disabled, network support is disabled, and FFmpeg is configured with `--disable-everything
--disable-autodetect` plus only the components used by the recorder: H.264 decoder/parser, AAC and
libx264 encoders, MP4/Matroska muxers, Matroska/MOV demuxers, the `file` protocol and the required
bitstream filters. x264 is built as a static library without CLI, OpenCL, lavf, ffms, gpac, swscale,
avs or interlaced support. No pkg-config files, examples or documentation are copied to `dist/`.

`make deps` configures both projects with the neutral prefix `/opt/uni2-mr` and installs through a
temporary staging directory, so no developer home path is embedded in the libraries.

### FFmpeg 7.1.1 `aom_film_grain.o` workaround

With only the H.264 decoder enabled, FFmpeg 7.1.1 builds `h2645_sei.o` (which references
`ff_aom_uninit_film_grain_params`) but omits `aom_film_grain.o` from `libavcodec.a` because
`CONFIG_HEVC_SEI` is disabled. `make deps` compiles `libavcodec/aom_film_grain.o` and adds that
existing object to `libavcodec.a` with `ar` before installing; no upstream source file is modified.

## Versions

| Component | Version / origin |
|---|---|
| FFmpeg | 7.1.1 (official `ffmpeg-7.1.1.tar.xz` release tarball) |
| x264 | commit `c24e06c2e184345ceb33eb20a15d1024d9fd3497` (`x264.pc` reports `0.164.x`) |
| Toolchain | `llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64` (i686-w64-mingw32) |
| NASM | 2.16.03 |
| Mod API | `AddonApi.h` v7 (see `native/include/AddonApi.h`) |

Exact URLs, checksums and the release compliance checklist are in [SOURCES.md](SOURCES.md).

## Licenses

FFmpeg is configured with `--enable-gpl` and `--enable-libx264`; x264 is GPLv2+. The resulting
static libraries and the DLL are distributed under the GPL (project license: GPL-3.0, see
[../LICENSE](../LICENSE)). License texts are in `licenses/`. Whenever the DLL or the prebuilt
libraries are redistributed, publish the corresponding source archives listed in
[SOURCES.md](SOURCES.md) together with the binaries (`make release` prepares the complete asset set).
