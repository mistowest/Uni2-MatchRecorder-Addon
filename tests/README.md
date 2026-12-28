# Tests

C++ (Win32) test tools used during development. Sources live here; binaries (`*.exe`) and the
`harness_work/` / `capture_work/` folders are generated locally and ignored by git.

Build all test tools from the repository root:

```bash
make deps         # builds static FFmpeg/x264 into third_party/dist (or extract win32-deps.zip)
make build        # build/MatchRecorderCore.dll
make test-tools   # tests/dll_harness.exe, capture_harness.exe, audio_probe.exe, encode_test.exe
```

Toolchain, Wine and prefix used in the examples:

```bash
TC="$HOME/build-uni2-mr/toolchain/llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64/bin"
WINE="$HOME/.local/share/Steam/compatibilitytools.d/GE-Proton11-17-x86_64/files/bin/wine"
PFX="$HOME/.local/share/Steam/steamapps/compatdata/2076010/pfx"
```

(Run the harness commands from this `tests/` folder. Adjust `WINE`/`PFX` for your Proton install.)

---

## `dll_harness.cpp` — DLL smoke test without the game

Loads `../build/MatchRecorderCore.dll` with a fake `Uni2AddonHost`, creates
`tests/harness_work/{addon_test,replays,out}` and writes `ipc/state.json` simulating:

1. idle state;
2. command `test` (5 s capture — no real D3D9 device, therefore no video);
3. online session with rematch: `prepare` → `started` → fake `.rep` → `ended` (attaches the `.rep` and
   keeps the capture) → `started` (match 2) → fake `.rep` → `ended` → `finish` (finalizes the video and
   copies the 2 `.rep` files into the series folder);
4. offline session with 2 matches without `.rep` (`prepare {offline:true}` → `started`/`ended` twice →
   `finish`), using profile `equilibrado` 30 fps;
5. unknown command (`bogus`) and `shutdown` + `FreeLibrary`.

Compile and run (via Wine/Proton):

```bash
"$TC/i686-w64-mingw32-clang++" -std=c++17 -O2 -static -o dll_harness.exe dll_harness.cpp -I ../native/include
rm -rf harness_work
WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./dll_harness.exe
```

The harness prints `host.json` after each step and `[hostlog]` lines. Expected output (summary):
`init -> 1`, `host_version: 1.3.0`, ACKs for online events (1..3) and offline events (4..8), `state`
alternating between `idle`/`capturing`/`ending`, English status texts (`Waiting for match`,
`Recording online series`, `Capture test started (5 s)`, `Unknown command: bogus`, ...), and
`shutdown returned`/`freed` at the end.

Set `MR_HARNESS_LANG` to exercise the native i18n catalog with the same harness:

```bash
MR_HARNESS_LANG=pt-BR WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./dll_harness.exe
MR_HARNESS_LANG=es    WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./dll_harness.exe
```

With `pt-BR`, for example, `status_text` becomes `Aguardando partida`, the test command reply becomes
`Teste de captura iniciado (5 s)`, the unknown command reply becomes `Comando desconhecido: bogus`,
errors become `arquivo de captura inválido ou sem vídeo`, and `host_config` becomes
`hook mmdevapi (somente jogo)` / `loopback do dispositivo padrão` / `libx264 interno`.

Expected output files in `harness_work/out/` (no real D3D9, so no video):

- `dummy_MR-20261228-020000/` — online series folder with the 2 `.rep` files
  (`dummy_MR-20261228-020000.rep` and `dummy2_MR-20261228-020000.rep`, original names); job `partial`
  with `reps=2`, `matches=2`, `offline=false`.
- `UNI2_20261228-020100/` — offline series folder (no `.rep`), job `failed` with `matches=2`,
  `offline=true`, `profile=equilibrado`, `out_width=0`/`out_height=0` (the profile is only applied when
  capture actually starts).
- `capture_test_*.mp4` in the root of `out/` — test job `failed` (no video frames).

Note: paths are relative to the current directory (`GetCurrentDirectoryA`), so run from `tests/` or
delete `harness_work/` between runs.

---

## `capture_harness.cpp` — real capture with fake D3D9 + DirectSound

Loads `../build/MatchRecorderCore.dll` with a fake host and a fake `IDirect3DDevice9` (1920×1080, own
vtable with `Present`, `GetBackBuffer`, `CreateRenderTarget`, `CreateOffscreenPlainSurface`,
`StretchRect`, `GetRenderTargetData`, `LockRect`, `UnlockRect`, `GetDesc`) and plays 440+660 Hz tones
through DirectSound8 on buffer swaps. The harness writes `state.json` (`prepare` → `started` → 2 s of
frames → `ended` with fake `.rep` → `finish`), counts `Present`/`StretchRect`/readback calls and
prints the time spent in `Present`.

Usage:

```bash
"$TC/i686-w64-mingw32-clang++" -std=c++17 -O2 -static -o capture_harness.exe capture_harness.cpp \
  -I ../native/include -ldsound -lole32 -luuid -luser32
rm -rf capture_work
WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./capture_harness.exe <seconds> <profile> <fps> <format> <encode>
```

Examples:

```bash
./capture_harness.exe 6 leve 60 mp4 copy
./capture_harness.exe 4 equilibrado 30 mkv copy
./capture_harness.exe 4 alto 60 mp4 copy
./capture_harness.exe 6 leve 60 mp4 encode
```

Environment variables for fallback tests:

- `MR_CAP_FAIL_STRETCH=1` — `StretchRect` fails; capture falls back to direct readback (1920×1080) and
  recreates the pool at native size, keeping the encode profile (e.g. `leve` 720p).
- `MR_CAP_FAIL_BB_READBACK=1` — `GetRenderTargetData` fails for the backbuffer; capture uses the
  fallback render-target path (`StretchRect` + readback), dropping frames while the fallback path is
  active, and still produces a valid video.

Expected output: `[hostlog]` lines including `Present hook installed`,
`event prepare/started/ended/finish`, `recording: pipeline ready <W>x<H> <fps>fps profile=<profile>
preset=<preset> threads=1 source=<W>x<H> audio=...`, `capture stopped job=... frames=<N> enc=<N> drop=0
audioPkts=<N>` and `finalized job=... status=ok folder=... reps=1 ...`; at the end,
`presentCalls=<N> stretch=<N> readback=<N>` and a video in
`capture_work/out/capdummy_MR-.../capdummy_MR-....mp4|mkv` plus the fake `.rep`.

Validation with `ffprobe` (example for `leve 60 mp4 copy`, 6 s):

```bash
f=capture_work/out/capdummy_MR-20261228-030000/capdummy_MR-20261228-030000.mp4
ffprobe -v error -show_entries stream=codec_name,width,height,avg_frame_rate,nb_frames,channels:format=duration,size -of csv=p=0 "$f"
ffmpeg -hide_banner -i "$f" -af volumedetect -vn -f null - 2>&1 | grep mean_volume
```

Results obtained (Wine/GE-Proton 11-17):

- `6 leve 60 mp4 copy` (re-run on v1.3.0): 1280×720, ~60 fps average (360/360 frames, 0 drops),
  H.264 + AAC 48 kHz stereo, 6.04 s, `status=ok`, 693,559 bytes; game audio only
  (`game audio (Wine DirectSound)`, `game only=yes`); `presentCalls=360 stretch=360 readback=360`.
- `4 equilibrado 30 mkv copy`: 1280×720, 30 fps, 120/120 frames, 0 drops, MKV.
- `4 alto 60 mp4 copy` (re-run on v1.3.0): 1920×1080, 60 fps, profile `alto`, `status=ok`, 4.03 s;
  174/240 frames captured and 66 dropped in the harness (the fake device's 1080p `memcpy` readback is
  slow; `framesDropped_` is expected when the encoder queue is full).
- `6 leve 60 mp4 encode`: libx264 `fast` re-encode at the configured CRF, smaller video.
- `MR_CAP_FAIL_STRETCH=1` (`3 leve 60 mp4 copy`, re-run on v1.3.0): fallback to direct 1920×1080
  readback → 720p encode, 179/180 frames, 0 drops, `status=ok`, `presentCalls=180 stretch=0
  readback=179`.
- `MR_CAP_FAIL_BB_READBACK=1` (`2 alto 60 mkv copy`, re-run on v1.3.0): fallback render-target path,
  79/120 frames captured, 41 dropped, valid 1920×1080 MKV, `status=ok`.

---

## `encode_test.cpp` — encode benchmark

Generates `N` synthetic frames (BGRA → YUV420P via libswscale), encodes with libx264 (preset, CRF 20,
tune zerolatency) and AAC 192 kbps, and writes an MKV/MP4 while measuring fps.

```bash
"$TC/i686-w64-mingw32-clang++" -std=c++17 -O2 -static -o encode_test.exe encode_test.cpp \
  -I ../third_party/dist/include -L ../third_party/dist/lib \
  -lavformat -lavcodec -lswresample -lswscale -lavutil -lx264 \
  -lbcrypt -lole32 -lshell32
WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./encode_test.exe [preset] [width] [height] [frames] [threads] [output]
```

Example: `./encode_test.exe veryfast 1920 1080 120 0 out.mkv`. With no arguments:
`veryfast 1920 1080 120 0 out.mkv`. Previous benchmarks on Wine 11 (32-bit): `ultrafast` 1080p ~99 fps,
`veryfast` 1080p ~77 fps, `ultrafast` 720p ~211 fps, `medium` 1080p ~54 fps.

---

## `audio_probe.cpp` — Wine audio hook probe

Installs the hook on entries 3/4 of Wine's `mmdevapi.dll` `IAudioRenderClient` vtable, plays a tone via
DirectSound8 and prints whether `GetBuffer`/`ReleaseBuffer` were called and the signal peak. Used to
validate the mechanism used by `audio_capture.cpp` on Wine.

```bash
"$TC/i686-w64-mingw32-clang++" -std=c++17 -O2 -static -o audio_probe.exe audio_probe.cpp \
  -ldsound -lole32 -loleaut32 -luuid -luser32 -ladvapi32
WINEDEBUG=-all WINEPREFIX="$PFX" "$WINE" ./audio_probe.exe
```

Expected output: mix format `tag=65534 ch=2 rate=48000 bits=32 block=8`, `vtbl=...` with
`GetBuffer`/`ReleaseBuffer`, and `RESULT gb>0 rb>0 bytes>0 peak>0`.
