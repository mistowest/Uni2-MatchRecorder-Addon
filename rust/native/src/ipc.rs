//! Lua-compatible JSON IPC worker.
//!
//! This milestone owns the Rust-side transport and heartbeat. It deliberately
//! does not acknowledge game events or claim to capture media until those
//! pipelines have been migrated and are active.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use match_recorder_core::protocol::IPC_PROTOCOL_VERSION;
use match_recorder_core::{CommandResult, HostState, IpcState};

const POLL_INTERVAL: Duration = Duration::from_millis(50);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(1);
const HOST_VERSION: &str = env!("CARGO_PKG_VERSION");
const NOT_READY_MESSAGE: &str =
    "This command is not available while the Rust media pipeline is being migrated.";

static RUNNING: AtomicBool = AtomicBool::new(false);
static WORKER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

#[derive(Debug, Clone)]
struct IpcPaths {
    state: PathBuf,
    host: PathBuf,
}

impl IpcPaths {
    fn new(addon_dir: &Path) -> Self {
        let ipc_dir = addon_dir.join("ipc");
        Self {
            state: ipc_dir.join("state.json"),
            host: ipc_dir.join("host.json"),
        }
    }
}

/// Starts the IPC worker for the add-on directory.
pub fn start(addon_dir: PathBuf) -> Result<(), String> {
    let mut worker = WORKER
        .lock()
        .map_err(|_| "IPC worker lock is poisoned".to_string())?;

    if worker.is_some() {
        return Ok(());
    }

    RUNNING.store(true, Ordering::Release);
    match thread::Builder::new()
        .name("match-recorder-ipc".into())
        .spawn(move || run(addon_dir))
    {
        Ok(handle) => {
            *worker = Some(handle);
            Ok(())
        }
        Err(error) => {
            RUNNING.store(false, Ordering::Release);
            Err(format!("failed to start IPC worker: {error}"))
        }
    }
}

/// Stops the worker and waits until its file operations have finished.
pub fn stop() {
    RUNNING.store(false, Ordering::Release);
    if let Ok(mut worker) = WORKER.lock() {
        if let Some(handle) = worker.take() {
            let _ = handle.join();
        }
    }
}

fn run(addon_dir: PathBuf) {
    let paths = IpcPaths::new(&addon_dir);
    let started = Instant::now();
    let mut last_heartbeat = Instant::now() - HEARTBEAT_INTERVAL;
    let mut last_session = String::new();
    let mut last_command_seq = 0_u64;
    let mut host = HostState::default();

    while RUNNING.load(Ordering::Acquire) {
        if let Some(state) = read_state(&paths.state) {
            if state.proto == IPC_PROTOCOL_VERSION {
                if state.session != last_session {
                    last_session.clone_from(&state.session);
                    last_command_seq = 0;
                    host.cmd_result = None;
                    host.ack_event = 0;
                }

                host.lua_session.clone_from(&state.session);
                host.output_dir.clone_from(&state.settings.output_dir);
                host.host_config.encoder = "Rust migration in progress".into();
                host.last_error.clear();

                if state.cmd.seq > 0 && state.cmd.seq != last_command_seq {
                    last_command_seq = state.cmd.seq;
                    host.cmd_seq = state.cmd.seq;
                    host.cmd_result = Some(CommandResult {
                        seq: state.cmd.seq,
                        ok: false,
                        message: NOT_READY_MESSAGE.into(),
                        at: unix_epoch_seconds(),
                    });
                }
            } else {
                host.last_error = format!(
                    "Unsupported IPC protocol version {}; expected {}",
                    state.proto, IPC_PROTOCOL_VERSION
                );
            }
        }

        if last_heartbeat.elapsed() >= HEARTBEAT_INTERVAL {
            host.proto = IPC_PROTOCOL_VERSION;
            host.host_pid = std::process::id();
            host.host_version = HOST_VERSION.into();
            host.updated_epoch = unix_epoch_seconds();
            host.updated_mono = started.elapsed().as_secs_f64();
            host.state = "idle".into();
            host.status_text = "Rust native host online".into();
            host.detail =
                "Lua IPC v1 connected; media capture is not active in this migration milestone."
                    .into();

            if let Err(error) = write_host_atomic(&paths.host, &host) {
                host.last_error = format!("failed to write host IPC: {error}");
            }
            last_heartbeat = Instant::now();
        }

        thread::sleep(POLL_INTERVAL);
    }
}

fn read_state(path: &Path) -> Option<IpcState> {
    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return None,
    };
    serde_json::from_str(&content).ok()
}

fn write_host_atomic(path: &Path, host: &HostState) -> std::io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "host IPC path has no parent",
        )
    })?;
    fs::create_dir_all(parent)?;

    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let content = serde_json::to_vec(host).map_err(|error| {
        std::io::Error::other(format!("host JSON serialization failed: {error}"))
    })?;
    fs::write(&temp, content)?;
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

fn unix_epoch_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("match-recorder-ipc-{nonce}"))
    }

    #[test]
    fn paths_preserve_the_existing_lua_ipc_contract() {
        let paths = IpcPaths::new(Path::new("addon"));
        assert_eq!(paths.state, Path::new("addon/ipc/state.json"));
        assert_eq!(paths.host, Path::new("addon/ipc/host.json"));
    }

    #[test]
    fn host_state_is_written_as_complete_json() {
        let dir = temp_dir();
        let paths = IpcPaths::new(&dir);
        let host = HostState {
            lua_session: "lua-session-1".into(),
            host_version: HOST_VERSION.into(),
            status_text: "Rust native host online".into(),
            ..HostState::default()
        };

        write_host_atomic(&paths.host, &host).expect("host state should be written");

        let decoded: HostState =
            serde_json::from_slice(&fs::read(&paths.host).expect("host file should exist"))
                .expect("host JSON should be valid");
        assert_eq!(decoded.lua_session, "lua-session-1");
        assert_eq!(decoded.status_text, "Rust native host online");

        fs::remove_dir_all(dir).expect("temporary directory should be removed");
    }

    #[test]
    fn lua_state_parser_accepts_protocol_v1_and_preserves_commands() {
        let json = r#"{
            "proto":1,
            "session":"lua-session-2",
            "cmd":{"seq":4,"name":"test_capture","arg":""},
            "settings":{"enabled":true,"format":"mp4"}
        }"#;
        let state: IpcState = serde_json::from_str(json).expect("Lua state should parse");
        assert_eq!(state.proto, IPC_PROTOCOL_VERSION);
        assert_eq!(state.session, "lua-session-2");
        assert_eq!(state.cmd.seq, 4);
        assert_eq!(state.cmd.name, "test_capture");
    }
}
