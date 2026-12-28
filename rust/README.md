# Rust rewrite

This workspace is the experimental Rust implementation of Match Recorder. It is
developed independently on `experimental/rust-rewrite`; the existing C++/Lua
implementation on `main` remains the behavioral reference during migration.

## Migration boundary

- **Lua stays in the add-on.** It continues to detect game state, identify
  matches/rematches, collect replay metadata, expose the HUD/settings UI and
  publish IPC v1.
- **Rust replaces the native C++ DLL.** The Rust native adapter owns the host
  lifecycle, IPC transport, D3D9 capture, audio capture, media encoding,
  muxing, recovery and finalization as those modules are migrated.
- The JSON contract remains `addon/ipc/state.json` and
  `addon/ipc/host.json`; no Lua rewrite is required for the native migration.

## Current implementation

- `match-recorder-core`: protocol v1 models and deterministic session reducer.
- `match-recorder-native`: API v7 Win32 x86 DLL exports and a Rust IPC worker.
- The IPC worker reads Lua state, writes an atomic host heartbeat and reports
  commands as unavailable until their native handlers are migrated.
- It intentionally does not acknowledge match events or claim to record media
  yet. The current milestone is transport/lifecycle plumbing, not a usable
  recording release.

## Planned migration sequence

1. Complete the Rust controller: event processing, commands, settings and job
   history while preserving Lua's IPC contract.
2. Replace the C++ D3D9 Present hook and frame staging/capture with Rust.
3. Replace WASAPI and Wine audio capture with Rust implementations.
4. Replace the FFmpeg C++ pipeline with Rust-owned encoding/muxing, retaining
   compatible output formats and quality behavior.
5. Port recovery, replay attachment, finalization and release packaging.
6. Remove the C++ implementation only after feature parity and in-game
   validation on Windows and Proton.

## Development checks

Run from the repository root:

    cargo fmt --all -- --check
    cargo test --workspace --all-targets
    cargo clippy --workspace --all-targets -- -D warnings

The CI also checks and builds the Win32 x86 DLL and verifies its required
UNI2 exports.
