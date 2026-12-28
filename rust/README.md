# Rust rewrite

This workspace is the experimental Rust implementation of Match Recorder. It is
being developed independently on the experimental/rust-rewrite branch; the
existing C++/Lua implementation on main remains the reference implementation.

## Architecture boundaries

- match-recorder-core: protocol v1 types and deterministic recording-series
  state machine. It has no operating-system or game-engine dependencies.
- Future platform adapter: UNI2 add-on ABI v7, Win32 x86 exports, D3D9 capture,
  WASAPI/Wine audio integration and lifecycle callbacks.
- Future media pipeline: frame/audio queues, encoder, container muxing, recovery
  and atomic finalization.
- Lua remains the UI and game-event source initially. Its existing JSON IPC
  contract is preserved while the native implementation is replaced.

## Current milestone

The first milestone implements and tests the IPC v1 data model and the lifecycle
reducer for prepare/start/end/rematch/finish/abort/shutdown. It does not yet
produce a loadable DLL or capture media.

Run from the repository root:

    cargo fmt --all -- --check
    cargo test --workspace
    cargo clippy --workspace --all-targets -- -D warnings
