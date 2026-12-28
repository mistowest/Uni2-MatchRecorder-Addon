//! Lua-compatible JSON IPC worker.
//!
//! The worker owns transport, event ordering and the Rust session reducer.
//! Lifecycle events remain unacknowledged until the media backend can perform
//! their side effects, preserving Lua's replay and finalization data.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use match_recorder_core::history::HistoryEntry;
use match_recorder_core::protocol::RecorderSettings;
use match_recorder_core::protocol::IPC_PROTOCOL_VERSION;
use match_recorder_core::{
    ApplyOutcome, CommandResult, HostState, IpcEvent, IpcState, JobRegistry, JobSummary,
    RecorderSession, ReplaySummary,
};

const POLL_INTERVAL: Duration = Duration::from_millis(50);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(1);
const HOST_VERSION: &str = env!("CARGO_PKG_VERSION");
const NOT_READY_MESSAGE: &str =
    "This command is not available while the Rust media pipeline is being migrated.";
const MEDIA_MIGRATION_DETAIL: &str =
    "Game events are observed but not acknowledged; Lua retains replay/finalization data until media capture is available.";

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
    let mut session = RecorderSession::default();
    let mut jobs = JobRegistry::default();
    let history_path = addon_dir.join("work").join("history.json");
    let mut history_snapshot = load_history(&history_path, &mut jobs);
    let mut host = HostState::default();

    while RUNNING.load(Ordering::Acquire) {
        if let Some(state) = read_state(&paths.state) {
            if state.proto == IPC_PROTOCOL_VERSION {
                if state.session != last_session {
                    last_session.clone_from(&state.session);
                    last_command_seq = 0;
                    session = RecorderSession::default();
                    host.cmd_result = None;
                    host.ack_event = 0;
                    host.cmd_seq = 0;
                }

                host.lua_session.clone_from(&state.session);
                host.output_dir.clone_from(&state.settings.output_dir);
                let mut settings = state.settings.clone();
                settings.normalize();
                host.host_config.encoder = "Rust media pipeline not yet available".into();
                host.last_error.clear();

                if let Err(error) = process_pending_events(
                    &state,
                    &mut session,
                    &mut jobs,
                    &settings,
                    unix_epoch_seconds(),
                ) {
                    host.last_error = format!("failed to observe Lua event: {error}");
                } else if let Err(error) =
                    persist_history_if_changed(&history_path, &jobs, &mut history_snapshot)
                {
                    host.last_error = format!("failed to persist recording history: {error}");
                }

                host.active_job.clone_from(&session.active_job);
                host.active_matches = session.matches_started.max(session.matches_ended);
                host.active_offline = session.offline;
                host.active_reps = 0;
                host.jobs = project_jobs(&jobs);

                if state.cmd.seq > 0 && state.cmd.seq > last_command_seq {
                    last_command_seq = state.cmd.seq;
                    host.cmd_seq = state.cmd.seq;
                    let (ok, message) =
                        handle_command(&state.cmd.name, &state.cmd.arg, &settings.output_dir);
                    host.cmd_result = Some(CommandResult {
                        seq: state.cmd.seq,
                        ok,
                        message,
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
            // Do not report "capturing": this milestone only observes events.
            host.state = "idle".into();
            host.status_text = "Rust native controller online".into();
            host.detail = MEDIA_MIGRATION_DETAIL.into();

            if let Err(error) = write_host_atomic(&paths.host, &host) {
                host.last_error = format!("failed to write host IPC: {error}");
            }
            last_heartbeat = Instant::now();
        }

        thread::sleep(POLL_INTERVAL);
    }
}

fn process_pending_events(
    state: &IpcState,
    session: &mut RecorderSession,
    jobs: &mut JobRegistry,
    settings: &RecorderSettings,
    now_epoch: u64,
) -> Result<(), String> {
    // Lua stores events in a string-keyed object; sort numerically rather than
    // relying on BTreeMap's lexical key ordering.
    let mut events: Vec<&IpcEvent> = state
        .events
        .values()
        .filter(|event| event.id > session.last_event_id)
        .collect();
    events.sort_by_key(|event| event.id);

    for event in events {
        // Apply to a candidate so malformed events never mutate the reducer.
        // The event is intentionally not acknowledged: it may require media
        // capture, replay copying or finalization that this milestone lacks.
        let mut candidate = session.clone();
        let outcome = candidate
            .apply(event, now_epoch)
            .map_err(|error| format!("event {}: {error}", event.id))?;
        apply_job_outcome(jobs, event, &outcome, settings, now_epoch);
        *session = candidate;
    }

    Ok(())
}

fn apply_job_outcome(
    jobs: &mut JobRegistry,
    event: &IpcEvent,
    outcome: &ApplyOutcome,
    settings: &RecorderSettings,
    now_epoch: u64,
) {
    let created_epoch = if event.time > 0 {
        event.time as f64
    } else {
        now_epoch as f64
    };

    match outcome {
        ApplyOutcome::Prepared => {
            if jobs.find_by_job_kind(&event.job, "match").is_none() {
                jobs.create(&event.job, "match", settings, created_epoch);
            }
        }
        ApplyOutcome::Replaced {
            previous_job,
            new_job,
        } => {
            if let Some(previous) = jobs.find_by_job_kind_mut(previous_job, "match") {
                previous.entry.status = "observed".into();
                previous.entry.finished_epoch = now_epoch as f64;
                previous.entry.note =
                    "Session replaced before media finalization was available.".into();
            }
            if jobs.find_by_job_kind(new_job, "match").is_none() {
                jobs.create(new_job, "match", settings, created_epoch);
            }
        }
        ApplyOutcome::MatchStarted { match_index } => {
            let managed = ensure_match_job(jobs, &event.job, settings, created_epoch);
            managed.entry.matches = managed.entry.matches.max(*match_index as i32);
            managed.entry.offline = event.payload.offline;
            if let Some(names) = &event.payload.chara_name {
                managed.entry.chara_name = names
                    .iter()
                    .cloned()
                    .map(serde_json::Value::String)
                    .collect();
            }
        }
        ApplyOutcome::MatchEnded { match_index } => {
            let managed = ensure_match_job(jobs, &event.job, settings, created_epoch);
            managed.entry.matches = managed.entry.matches.max(*match_index as i32);
            managed.entry.offline = event.payload.offline;
            if let Some(ending) = &event.payload.ending {
                managed.entry.ending.clone_from(ending);
            }
            if let Some(winner) = event.payload.winner {
                managed.entry.winner = winner;
            }
            if let Some(names) = &event.payload.chara_name {
                managed.entry.chara_name = names
                    .iter()
                    .cloned()
                    .map(serde_json::Value::String)
                    .collect();
            }
            if let Some(rep_name) = &event.payload.rep_name {
                managed.entry.rep_name.clone_from(rep_name);
                managed.entry.rep = rep_name.clone();
                managed.entry.rep_bytes = event.payload.rep_bytes.unwrap_or(0) as i64;
                managed.entry.rep_count += 1;
                managed.entry.reps.push(serde_json::json!({
                    "rep_name": rep_name,
                    "match_index": match_index,
                    "offline": event.payload.offline,
                    "saved_epoch": now_epoch,
                    "report": {}
                }));
            }
        }
        ApplyOutcome::ReplayOnly => {
            let managed = ensure_match_job(jobs, &event.job, settings, created_epoch);
            managed.entry.status = "replay_only".into();
            managed.entry.finished_epoch = now_epoch as f64;
            if let Some(rep_name) = &event.payload.rep_name {
                managed.entry.rep_name.clone_from(rep_name);
                managed.entry.rep = rep_name.clone();
                managed.entry.rep_bytes = event.payload.rep_bytes.unwrap_or(0) as i64;
                managed.entry.rep_count += 1;
                managed.entry.reps.push(serde_json::json!({
                    "rep_name": rep_name,
                    "match_index": event.payload.match_index.unwrap_or(0),
                    "offline": event.payload.offline,
                    "saved_epoch": now_epoch,
                    "report": {}
                }));
            }
        }
        ApplyOutcome::Finalize { job, reason } => {
            if let Some(managed) = jobs.find_by_job_kind_mut(job, "match") {
                managed.entry.status = "observed".into();
                managed.entry.finished_epoch = now_epoch as f64;
                if let Some(reason) = reason {
                    managed.entry.note.clone_from(reason);
                }
                managed.entry.note.push_str(
                    " Media capture/finalization is not implemented in the Rust host yet.",
                );
            }
        }
        ApplyOutcome::Aborted { job } => {
            if let Some(managed) = jobs.find_by_job_kind_mut(job, "match") {
                managed.entry.status = "aborted".into();
                managed.entry.finished_epoch = now_epoch as f64;
            }
        }
        ApplyOutcome::IgnoredDuplicate
        | ApplyOutcome::IgnoredStale
        | ApplyOutcome::IgnoredUnrelatedJob
        | ApplyOutcome::Noop => {}
    }
}

fn ensure_match_job<'a>(
    jobs: &'a mut JobRegistry,
    job: &str,
    settings: &RecorderSettings,
    created_epoch: f64,
) -> &'a mut match_recorder_core::ManagedJob {
    if jobs.find_by_job_kind(job, "match").is_none() {
        jobs.create(job, "match", settings, created_epoch);
    }
    jobs.find_by_job_kind_mut(job, "match")
        .expect("job was just created or already existed")
}

fn project_jobs(jobs: &JobRegistry) -> Vec<JobSummary> {
    jobs.latest(12)
        .iter()
        .map(|managed| {
            let entry: &HistoryEntry = &managed.entry;
            JobSummary {
                job: entry.job.clone(),
                kind: entry.kind.clone(),
                status: entry.status.clone(),
                title: entry.title.clone(),
                video: (!entry.video.is_empty()).then(|| entry.video.clone()),
                rep: (!entry.rep.is_empty()).then(|| entry.rep.clone()),
                folder: entry.folder.clone(),
                duration: entry.duration,
                size: entry.size.max(0) as u64,
                format: entry.format.clone(),
                encode: entry.encode.clone(),
                crf: entry.crf.clamp(0, u8::MAX as i32) as u8,
                created_epoch: entry.created_epoch.max(0.0) as u64,
                finished_epoch: entry.finished_epoch.max(0.0) as u64,
                ending: entry.ending.clone(),
                winner: entry.winner,
                chara_name: entry
                    .chara_name
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", "),
                error: entry.error.clone(),
                note: entry.note.clone(),
                rep_name: entry.rep_name.clone(),
                rep_bytes: entry.rep_bytes.max(0) as u64,
                offline: entry.offline,
                matches: entry.matches.max(0) as u32,
                rep_count: entry.rep_count.max(0) as u32,
                reps: entry
                    .reps
                    .iter()
                    .map(|replay| ReplaySummary {
                        name: replay
                            .get("rep_name")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        path: replay
                            .get("path")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        rep_name: replay
                            .get("rep_name")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        match_index: replay
                            .get("match_index")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or_default() as u32,
                        ending: replay
                            .get("ending")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        winner: replay
                            .get("winner")
                            .and_then(serde_json::Value::as_i64)
                            .unwrap_or(-1) as i32,
                        chara_name: replay
                            .get("chara_name")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        rep_bytes: replay
                            .get("rep_bytes")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or_default(),
                        offline: replay
                            .get("offline")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false),
                    })
                    .collect(),
                profile: entry.profile.clone(),
                out_width: entry.out_width.max(0) as u32,
                out_height: entry.out_height.max(0) as u32,
            }
        })
        .collect()
}

fn handle_command(name: &str, _arg: &str, output_dir: &str) -> (bool, String) {
    match name {
        "open_folder" => {
            let path = resolve_output_dir(output_dir);
            match open_output_folder(&path) {
                Ok(()) => (true, format!("Opened output folder: {}", path.display())),
                Err(error) => (false, format!("Could not open output folder: {error}")),
            }
        }
        "test" => (false, NOT_READY_MESSAGE.into()),
        "" => (false, "Command name is empty".into()),
        other => (false, format!("Unknown command: {other}")),
    }
}

fn resolve_output_dir(configured: &str) -> PathBuf {
    let configured = configured.trim();
    let wine = cfg!(windows) && std::env::var_os("WINEPREFIX").is_some();
    let home = if wine {
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("LOGNAME"))
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_else(|_| "user".into());
        PathBuf::from(format!("Z:\\home\\{user}"))
    } else if cfg!(windows) {
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Users\Default"))
    } else {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"))
    };

    if configured.is_empty() {
        return home.join("Videos").join("UNI2-Recordings");
    }
    if configured == "~" {
        return home;
    }
    if let Some(relative) = configured.strip_prefix("~/") {
        return home.join(relative);
    }

    if wine {
        if configured.starts_with('/') {
            return PathBuf::from(format!("Z:{}", configured.replace('/', "\\")));
        }
        if configured.starts_with("Z:") || configured.starts_with("\\\\") {
            return PathBuf::from(configured.replace('/', "\\"));
        }
        return home.join(configured);
    }

    let path = PathBuf::from(configured);
    if path.is_absolute() {
        path
    } else {
        home.join(path)
    }
}

fn open_output_folder(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|error| format!("create directory: {error}"))?;
    open_folder(path).map_err(|error| format!("launch file manager: {error}"))
}

#[cfg(windows)]
fn open_folder(path: &Path) -> std::io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            window: *mut c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show_command: i32,
        ) -> *mut c_void;
    }

    let operation: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    let file: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            ptr::null(),
            ptr::null(),
            1,
        )
    };
    if (result as isize) <= 32 {
        Err(std::io::Error::other(format!(
            "ShellExecuteW returned {}",
            result as isize
        )))
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn open_folder(path: &Path) -> std::io::Result<()> {
    std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
}

fn load_history(path: &Path, jobs: &mut JobRegistry) -> Vec<u8> {
    let content = match fs::read(path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return serde_json::to_vec(&jobs.history()).unwrap_or_default();
        }
        Err(_) => return serde_json::to_vec(&jobs.history()).unwrap_or_default(),
    };

    if let Ok(entries) = serde_json::from_slice::<Vec<HistoryEntry>>(&content) {
        for entry in entries {
            if entry.is_persistable() {
                jobs.register(entry, None);
            }
        }
        return serde_json::to_vec(&jobs.history()).unwrap_or_default();
    }

    // Preserve an unreadable legacy file until a valid completed job changes history.
    content
}

fn persist_history_if_changed(
    path: &Path,
    jobs: &JobRegistry,
    previous: &mut Vec<u8>,
) -> std::io::Result<()> {
    let content = serde_json::to_vec(&jobs.history()).map_err(|error| {
        std::io::Error::other(format!("history JSON serialization failed: {error}"))
    })?;
    if content == *previous {
        return Ok(());
    }

    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "history path has no parent",
        )
    })?;
    fs::create_dir_all(parent)?;

    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    fs::write(&temp, &content)?;
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }

    *previous = content;
    Ok(())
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
    use match_recorder_core::{EventPayload, IpcEventKind};

    fn temp_dir() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("match-recorder-ipc-{nonce}"))
    }

    fn event(id: u64, kind: IpcEventKind, job: &str) -> IpcEvent {
        IpcEvent {
            id,
            kind,
            job: job.into(),
            clock: 0.0,
            time: 0,
            payload: EventPayload::default(),
        }
    }

    #[test]
    fn test_capture_command_stays_unavailable_until_media_backend_exists() {
        let (ok, message) = handle_command("test", "", "/tmp/recordings");
        assert!(!ok);
        assert_eq!(message, NOT_READY_MESSAGE);
    }

    #[test]
    fn unknown_commands_return_an_explicit_failure() {
        let (ok, message) = handle_command("delete_everything", "", "");
        assert!(!ok);
        assert_eq!(message, "Unknown command: delete_everything");
    }

    #[test]
    fn configured_absolute_output_directory_is_preserved() {
        if !cfg!(windows) {
            assert_eq!(
                resolve_output_dir("/tmp/uni2-recordings"),
                PathBuf::from("/tmp/uni2-recordings")
            );
        }
    }

    #[test]
    fn history_is_loaded_and_persisted_in_the_legacy_work_directory() {
        let dir = temp_dir();
        let history_path = dir.join("work").join("history.json");
        let original = HistoryEntry {
            job: "finished-series".into(),
            status: "ok".into(),
            title: "finished-series".into(),
            created_epoch: 100.0,
            ..HistoryEntry::default()
        };
        let mut jobs = JobRegistry::default();
        jobs.register(original, None);
        let mut snapshot = Vec::new();

        persist_history_if_changed(&history_path, &jobs, &mut snapshot)
            .expect("completed history is written atomically");
        assert!(history_path.is_file());

        let mut restored = JobRegistry::default();
        let restored_snapshot = load_history(&history_path, &mut restored);
        assert_eq!(restored.latest(1)[0].entry.job, "finished-series");
        assert_eq!(restored.history().len(), 1);
        assert_eq!(restored_snapshot, snapshot);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn history_persistence_ignores_active_jobs_and_does_not_rewrite_unchanged_data() {
        let dir = temp_dir();
        let history_path = dir.join("work").join("history.json");
        let mut jobs = JobRegistry::default();
        jobs.register(
            HistoryEntry {
                job: "finished-series".into(),
                status: "ok".into(),
                created_epoch: 100.0,
                ..HistoryEntry::default()
            },
            None,
        );
        let mut snapshot = Vec::new();
        persist_history_if_changed(&history_path, &jobs, &mut snapshot)
            .expect("completed history is initially written");
        let original = fs::read(&history_path).expect("history can be read");

        jobs.register(
            HistoryEntry {
                job: "active-series".into(),
                status: "recording".into(),
                created_epoch: 101.0,
                ..HistoryEntry::default()
            },
            None,
        );
        persist_history_if_changed(&history_path, &jobs, &mut snapshot)
            .expect("active jobs do not change persistent history");
        let unchanged = fs::read(&history_path).expect("history remains readable");
        assert_eq!(unchanged, original);
        assert_eq!(snapshot, original);

        let _ = fs::remove_dir_all(dir);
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
            "cmd":{"seq":4,"name":"test","arg":""},
            "settings":{"enabled":true,"format":"mp4"}
        }"#;
        let state: IpcState = serde_json::from_str(json).expect("Lua state should parse");
        assert_eq!(state.proto, IPC_PROTOCOL_VERSION);
        assert_eq!(state.session, "lua-session-2");
        assert_eq!(state.cmd.seq, 4);
        assert_eq!(state.cmd.name, "test");
    }

    #[test]
    fn pending_events_are_applied_in_numeric_order_but_not_acknowledged() {
        let mut state = IpcState::default();
        state
            .events
            .insert("10".into(), event(10, IpcEventKind::Finish, "series"));
        state
            .events
            .insert("2".into(), event(2, IpcEventKind::Prepare, "series"));
        state
            .events
            .insert("3".into(), event(3, IpcEventKind::Started, "series"));

        let mut session = RecorderSession::default();
        let mut jobs = JobRegistry::default();
        process_pending_events(
            &state,
            &mut session,
            &mut jobs,
            &RecorderSettings::default(),
            1_000,
        )
        .expect("events should be observed");
        assert_eq!(jobs.latest(1)[0].job, "series");

        assert_eq!(session.last_event_id, 10);
        assert_eq!(session.active_job, None);
    }

    #[test]
    fn malformed_event_is_not_committed() {
        let mut state = IpcState::default();
        state
            .events
            .insert("1".into(), event(1, IpcEventKind::Prepare, ""));

        let mut session = RecorderSession::default();
        let mut jobs = JobRegistry::default();
        assert!(process_pending_events(
            &state,
            &mut session,
            &mut jobs,
            &RecorderSettings::default(),
            1_000,
        )
        .is_err());
        assert_eq!(session.last_event_id, 0);
        assert_eq!(session.active_job, None);
    }

    #[test]
    fn replay_end_event_remains_observed_when_delayed() {
        let mut state = IpcState::default();
        state
            .events
            .insert("1".into(), event(1, IpcEventKind::Prepare, "series"));
        let mut ended = event(2, IpcEventKind::Ended, "series");
        ended.payload.match_index = Some(1);
        state.events.insert("2".into(), ended);

        let mut session = RecorderSession::default();
        let mut jobs = JobRegistry::default();
        process_pending_events(
            &state,
            &mut session,
            &mut jobs,
            &RecorderSettings::default(),
            10_000,
        )
        .expect("ended events are observed after the normal age window");
        assert_eq!(jobs.latest(1)[0].entry.matches, 1);

        assert_eq!(session.last_event_id, 2);
        assert_eq!(session.matches_ended, 1);
    }
}
