# Third-party sources and license compliance

`MatchRecorderCore.dll` statically links **FFmpeg 7.1.1** and **x264**. FFmpeg is built with
`--enable-gpl --enable-libx264`, and x264 is GPLv2+ (with a commercial licensing option). The static
libraries, the DLL and the release packages that contain them are distributed under the GPL; the
project's own license is in [../LICENSE](../LICENSE).

## Pinned upstream sources

| Component | Version | Upstream archive | SHA-256 | License |
|---|---|---|---|---|
| FFmpeg | 7.1.1 | <https://ffmpeg.org/releases/ffmpeg-7.1.1.tar.xz> | `733984395e0dbbe5c046abda2dc49a5544e7e0e1e2366bba849222ae9e3a03b1` | GPL-2.0-or-later (built with `--enable-gpl`) |
| x264 | commit `c24e06c2e184345ceb33eb20a15d1024d9fd3497` (2024-09-17) | <https://github.com/mirror/x264/archive/c24e06c2e184345ceb33eb20a15d1024d9fd3497.tar.gz> | `090d730e867fc63631782a1287974635d1237d0fa7c6fd1d09fd543620a56689` | GPL-2.0-or-later (or commercial; see `licenses/x264-COPYING`) |

Both upstream archives are used **unmodified**. The complete build recipe is the `make deps` target
in [../Makefile](../Makefile):

- downloads the two archives into `third_party/cache/` and verifies their SHA-256 checksums;
- builds static `i686-w64-mingw32` libraries with one GNU MinGW-w64 i686 toolchain and the neutral
  configure prefix `/opt/uni2-mr`, recording the compiler version and configuration identifier in
  `third_party/dist/.matchrecorder-deps` (the same toolchain links the Rust DLL);
- installs only the headers and six static libraries needed by the DLL into `third_party/dist/`
  (`libavcodec`, `libavformat`, `libavutil`, `libswscale`, `libswresample`, `libx264`);
- configures FFmpeg minimally (`--enable-static --disable-programs --disable-doc
  --disable-everything --disable-autodetect --disable-network --disable-avdevice --disable-avfilter
  --disable-postproc`, `--enable-gpl --enable-libx264`) with only the H.264 decoder/parser, AAC and
  libx264 encoders, MP4/Matroska muxers, Matroska/MOV demuxers and the `file` protocol;
- configures x264 as a static library without CLI, OpenCL, lavf, ffms, gpac, swscale, avs or
  interlaced support.

### FFmpeg 7.1.1 `aom_film_grain.o` workaround

In this minimal configuration FFmpeg 7.1.1 compiles `libavcodec/h2645_sei.o` (which references
`ff_aom_uninit_film_grain_params`) but only adds `aom_film_grain.o` to `libavcodec.a` when
`CONFIG_HEVC_SEI` is enabled. `make deps` builds `libavcodec/aom_film_grain.o` and adds that existing
object to `libavcodec.a` with `ar` before installing. No FFmpeg source file is patched.

## Corresponding source for binary releases

## GitHub Release contents and corresponding source

The automated GitHub Release publishes exactly two files:

| Asset | Contents |
|---|---|
| `MatchRecorder-<version>.zip` | Lua add-on, logo, manifest and `MatchRecorderCore.dll` (with FFmpeg/x264 statically linked) |
| `MatchRecorder-<version>.zip.sha256` | SHA-256 checksum for the add-on package |

No standalone FFmpeg executable, static-library bundle, FFmpeg source archive or x264 source
archive is attached to the release. This does not remove the source-code obligations that apply to
the distributed DLL. The corresponding upstream source archives are identified by the exact URLs and
checksums in the table above; the build recipe is in the root `Makefile`. Keep the source versions,
checksums, build configuration and license texts available for as long as the binary is distributed.
License texts are in `third_party/licenses/`.
