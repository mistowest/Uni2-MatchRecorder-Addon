//! Legacy-compatible native controller state machine, recovery and finalization.
//!
//! The C++ controller in native/src/controller.cpp remains the behavioral
//! reference. This module owns the same IPC state transitions, reply/status
//! strings, history persistence, replay attachment, startup recovery and
//! finalization rules while delegating media work through [`MediaBackend`].

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::history::{
    load_history, parse_settings_value, persist_history_if_changed, HistoryEntry,
};
use crate::host::{CommandResult, HostConfig, HostState, JobSummary};
use crate::i18n::{format_for, translate_for, TextArg};
use crate::jobs::JobRegistry;
use crate::media::{CaptureConfig, CaptureResult, CaptureSession, MediaBackend};
use crate::platform::{
    self, base_name_text, cleanup_stale_parts, copy_file_atomic, delete_file_quiet, dir_name_text,
    ensure_dir_result, extract_mr_job_id, file_exists, file_mtime_epoch, file_size, file_stamp,
    is_dir, join_path, list_files, local_time_stamp, move_file_replace, now_steady_seconds,
    now_unix_double, os_error_code, read_text_file, replace_raw_suffix, replay_stem,
    sanitize_job_key, sanitize_stem, shell_open_folder, unique_dir_path, unique_file_path,
    unique_output_base, unix_epoch_seconds_i64, write_text_atomic, PlatformEnv, NATIVE_VERSION,
};
use crate::protocol::{EventPayload, IpcEvent, IpcEventKind, RecorderSettings};

pub const LOOP_SLEEP_MS: u64 = 50;
pub const HOST_JSON_INTERVAL_SECONDS: f64 = 1.0;
pub const STALE_TIMEOUT_SECONDS: f64 = 20.0;
pub const MAX_CAPTURE_SECONDS: f64 = 1800.0;
pub const TEST_SECONDS: f64 = 5.0;
pub const EVENT_MAX_AGE_SECONDS: f64 = 8.0;
pub const SHUTDOWN_GRACE_SECONDS: f64 = 5.0;
pub const MAX_HISTORY_ENTRIES: usize = 40;
pub const MAX_JOBS_IN_HOST_JSON: usize = 12;
pub const MAX_INTERNAL_TEXT: usize = 300;
pub const PROTOCOL_VERSION: u32 = 1;

fn tr(language: &str, key: &str) -> &'static str {
    translate_for(language, key)
}

fn trf(language: &str, key: &str, args: &[TextArg<'_>]) -> String {
    format_for(language, key, args)
}

fn truncate_text(text: &str, max_len: usize) -> String {
    if text.len() <= max_len {
        return text.to_owned();
    }
    let mut end = max_len;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

fn normalize_language(language: &str) -> &'static str {
    crate::history::normalize_language(language)
}

fn settings_to_json(settings: &RecorderSettings) -> Value {
    serde_json::to_value(settings).unwrap_or_else(|_| json!({}))
}

fn v_string(value: &Value, key: &str, fallback: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(fallback)
        .to_owned()
}

fn v_number(value: &Value, key: &str, fallback: f64) -> f64 {
    value.get(key).and_then(Value::as_f64).unwrap_or(fallback)
}

fn v_int(value: &Value, key: &str, fallback: i32) -> i32 {
    value
        .get(key)
        .and_then(Value::as_f64)
        .map_or(fallback, |number| number as i32)
}

fn v_int64(value: &Value, key: &str, fallback: i64) -> i64 {
    value
        .get(key)
        .and_then(Value::as_f64)
        .map_or(fallback, |number| number as i64)
}

fn v_bool(value: &Value, key: &str, fallback: bool) -> bool {
    match value.get(key) {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|number| number != 0.0),
        _ => fallback,
    }
}

fn is_number(value: Option<&Value>) -> bool {
    value.is_some_and(Value::is_number)
}

fn append_note(note: &mut String, message: &str) {
    if note.is_empty() {
        note.push_str(message);
    } else {
        note.push_str("; ");
        note.push_str(message);
    }
}

fn add_note_unique(notes: &mut Vec<String>, message: &str) {
    if !message.is_empty() && !notes.iter().any(|existing| existing == message) {
        notes.push(message.to_owned());
    }
}

fn payload_to_value(payload: &EventPayload) -> Value {
    let mut map = Map::new();
    map.insert("offline".into(), Value::Bool(payload.offline));
    if let Some(side) = payload.local_side {
        map.insert("local_side".into(), json!(side));
    }
    if let Some(index) = payload.match_index {
        map.insert("match_index".into(), json!(index));
    }
    if let Some(clock) = payload.start_clock {
        map.insert("start_clock".into(), json!(clock));
    }
    map.insert("fallback".into(), Value::Bool(payload.fallback));
    if let Some(ending) = &payload.ending {
        map.insert("ending".into(), Value::String(ending.clone()));
    }
    if let Some(winner) = payload.winner {
        map.insert("winner".into(), json!(winner));
    }
    if let Some(chara) = &payload.chara {
        map.insert("chara".into(), json!(chara));
    }
    if let Some(chara_name) = &payload.chara_name {
        map.insert("chara_name".into(), json!(chara_name));
    }
    if let Some(steam_id) = &payload.steam_id {
        map.insert("steam_id".into(), json!(steam_id));
    }
    map.insert(
        "rep_name".into(),
        Value::String(payload.rep_name.clone().unwrap_or_default()),
    );
    map.insert("rep_bytes".into(), json!(payload.rep_bytes.unwrap_or(0)));
    map.insert(
        "save_error".into(),
        Value::String(payload.save_error.clone().unwrap_or_default()),
    );
    map.insert("no_capture".into(), Value::Bool(payload.no_capture));
    if let Some(reason) = &payload.reason {
        map.insert("reason".into(), Value::String(reason.clone()));
    }
    Value::Object(map)
}

#[derive(Debug, Clone)]
pub struct ReplayAttachment {
    pub rep_name: String,
    pub report: Value,
    pub match_index: i32,
    pub offline: bool,
    pub saved_epoch: f64,
}

#[derive(Debug, Clone)]
pub struct CaptureData {
    pub job: String,
    pub kind: String,
    pub entry_uid: String,
    pub settings: RecorderSettings,
    pub raw_path: PathBuf,
    pub meta_path: PathBuf,
    pub started_epoch: f64,
    pub started_event_epoch: f64,
    pub has_started_event: bool,
    pub ended_epoch: f64,
    pub has_ended: bool,
    pub stop_at: f64,
    pub has_stop_at: bool,
    pub offline: bool,
    pub matches_started: i32,
    pub matches_ended: i32,
    pub replays: Vec<ReplayAttachment>,
    pub report: Value,
    pub rep_name: String,
    pub note: String,
    pub reason: String,
    pub audio_note: String,
}

impl CaptureData {
    fn new(
        job: &str,
        kind: &str,
        entry_uid: &str,
        settings: &RecorderSettings,
        raw_path: PathBuf,
        meta_path: PathBuf,
        started_epoch: f64,
    ) -> Self {
        Self {
            job: job.into(),
            kind: kind.into(),
            entry_uid: entry_uid.into(),
            settings: settings.clone(),
            raw_path,
            meta_path,
            started_epoch,
            started_event_epoch: 0.0,
            has_started_event: false,
            ended_epoch: 0.0,
            has_ended: false,
            stop_at: 0.0,
            has_stop_at: false,
            offline: false,
            matches_started: 0,
            matches_ended: 0,
            replays: Vec::new(),
            report: json!({}),
            rep_name: String::new(),
            note: String::new(),
            reason: String::new(),
            audio_note: String::new(),
        }
    }
}

pub struct CaptureState {
    pub data: CaptureData,
    pub session: Option<Box<dyn CaptureSession>>,
}

#[derive(Debug, Clone)]
pub struct FinalizeTask {
    pub cap: CaptureData,
    pub reason: String,
    pub stop_epoch: f64,
    pub language: String,
}

/// Prepared finalization work. Pending replay merging happens while the
/// controller is locked; media probing/remuxing/copying runs from
/// [`execute_finalize`] outside the lock; [`Controller::commit_finalize`]
/// applies the result under the lock.
pub struct FinalizeWork {
    cap: CaptureData,
    job_id: String,
    kind: String,
    settings: RecorderSettings,
    uid: String,
    #[allow(dead_code)]
    reason: String,
    language: String,
    env: PlatformEnv,
    report: Value,
}

#[derive(Debug, Clone)]
pub struct FinalizeReport {
    status: String,
    video_path: Option<PathBuf>,
    video_display: String,
    rep_display: String,
    reps_json: Vec<Value>,
    folder_base: String,
    base: String,
    base_out_dir: PathBuf,
    folder_display: String,
    duration: f64,
    size: i64,
    out_width: i32,
    out_height: i32,
    fmt: String,
    encode: String,
    crf: i32,
    error: String,
    note: String,
}

#[derive(Debug, Clone)]
pub enum FinalizeExecution {
    Completed(Box<FinalizeReport>),
    Deferred,
    /// Finalization panicked; mirror the legacy catch block that marks the
    /// entry failed with an internal error while preserving the raw capture.
    Panicked,
}

/// Result of [`Controller::apply_state_value`], allowing the worker to know
/// whether a valid protocol v1 payload was accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateApply {
    Accepted,
    UnsupportedProtocol,
    Invalid,
}

pub struct Controller {
    env: PlatformEnv,
    backend: Arc<dyn MediaBackend>,
    settings: RecorderSettings,
    output_dir: PathBuf,
    jobs: JobRegistry,
    pending_replays: HashMap<String, Value>,
    capture: Option<CaptureState>,
    session: String,
    ack_event: i64,
    cmd_seq: i64,
    cmd_result: Option<CommandResult>,
    last_state_epoch: f64,
    last_state_size: u64,
    last_state_mtime: i64,
    have_state_stamp: bool,
    last_error: String,
    unpaired_scanned: bool,
    history_snapshot: Vec<u8>,
    tasks: VecDeque<FinalizeTask>,
    dirty: bool,
    last_host_write_mono: f64,
    last_host_fail_mono: f64,
    started_steady: f64,
    started: bool,
}

impl Controller {
    pub fn new(env: PlatformEnv, backend: Arc<dyn MediaBackend>) -> Self {
        let settings = RecorderSettings::default();
        let output_dir = env.resolve_output_dir(&settings.output_dir);
        Self {
            env,
            backend,
            settings,
            output_dir,
            jobs: JobRegistry::default(),
            pending_replays: HashMap::new(),
            capture: None,
            session: String::new(),
            ack_event: 0,
            cmd_seq: 0,
            cmd_result: None,
            last_state_epoch: 0.0,
            last_state_size: 0,
            last_state_mtime: 0,
            have_state_stamp: false,
            last_error: String::new(),
            unpaired_scanned: false,
            history_snapshot: Vec::new(),
            tasks: VecDeque::new(),
            dirty: false,
            last_host_write_mono: -1000.0,
            last_host_fail_mono: -1000.0,
            started_steady: 0.0,
            started: false,
        }
    }

    pub fn env(&self) -> &PlatformEnv {
        &self.env
    }

    pub fn settings(&self) -> &RecorderSettings {
        &self.settings
    }

    pub fn output_dir(&self) -> &Path {
        &self.output_dir
    }

    pub fn jobs(&self) -> &JobRegistry {
        &self.jobs
    }

    pub fn capture(&self) -> Option<&CaptureData> {
        self.capture.as_ref().map(|capture| &capture.data)
    }

    pub fn session(&self) -> &str {
        &self.session
    }

    pub fn ack_event(&self) -> i64 {
        self.ack_event
    }

    pub fn cmd_seq(&self) -> i64 {
        self.cmd_seq
    }

    pub fn last_error(&self) -> &str {
        &self.last_error
    }

    pub fn last_state_epoch(&self) -> f64 {
        self.last_state_epoch
    }

    pub fn has_pending_finalize(&self) -> bool {
        !self.tasks.is_empty()
    }

    pub fn language(&self) -> String {
        normalize_language(&self.settings.language).to_owned()
    }

    fn log(&self, level: i32, message: &str) {
        let path = self.env.log_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let stamp = local_time_stamp(unix_epoch_seconds_i64(), "%H:%M:%S");
        let prefix = match level {
            2 => "ERROR ",
            1 => "WARN ",
            _ => "",
        };
        if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(file, "[{stamp}] {prefix}{message}");
        }
    }

    fn rotate_log(&self) {
        let path = self.env.log_path();
        if file_size(&path) > 2 * 1024 * 1024 {
            let old = join_path(&self.env.work_dir, "native.old.log");
            delete_file_quiet(&old);
            let _ = move_file_replace(&path, &old);
        }
    }

    pub fn initialize(&mut self, now_epoch: f64, steady_now: f64) {
        if self.started {
            return;
        }
        // EnsureDir result is ignored in the legacy controller.
        let _ = ensure_dir_result(&self.env.ipc_dir);
        let _ = ensure_dir_result(&self.env.work_dir);
        self.rotate_log();
        self.settings = RecorderSettings::default();
        self.settings.normalize();
        crate::i18n::set_language(&self.settings.language);
        self.output_dir = self.env.resolve_output_dir(&self.settings.output_dir);
        self.history_snapshot = load_history(&self.env.history_path(), &mut self.jobs);
        cleanup_stale_parts(&self.env.resolve_output_dir(""));
        self.dirty = false;
        self.started_steady = steady_now;
        self.started = true;
        self.recover_pending();
        self.write_host_json_at(now_epoch, steady_now);
        self.log(
            0,
            &format!(
                "native controller ready (v{NATIVE_VERSION}, wine={})",
                if self.env.is_wine { 1 } else { 0 }
            ),
        );
    }

    fn save_history(&mut self) {
        if let Err(error) = persist_history_if_changed(
            &self.env.history_path(),
            &self.jobs,
            &mut self.history_snapshot,
        ) {
            self.log(1, &format!("failed to save history: {error}"));
        }
    }

    /// Create and register a job entry, matching legacy MakeEntry wall-clock
    /// timestamps and UID collision suffixes.
    fn make_entry(&mut self, job: &str, kind: &str, settings: &RecorderSettings) -> String {
        let now = now_unix_double();
        let entry = HistoryEntry {
            job: job.into(),
            kind: kind.into(),
            status: "recording".into(),
            title: job.into(),
            format: settings.format.clone(),
            encode: settings.encode.clone(),
            crf: i32::from(settings.crf),
            profile: settings.quality.clone(),
            created_epoch: now,
            finished_epoch: 0.0,
            winner: -1,
            chara_name: Vec::new(),
            reps: Vec::new(),
            ..HistoryEntry::default()
        };
        let base_uid = format!("{job}:{now:.3}");
        self.jobs.register(entry, Some(&base_uid)).uid.clone()
    }

    fn write_capture_meta(&self, cap: &CaptureData, with_stop: bool, stop_epoch: f64) {
        let meta = self.build_meta(cap, with_stop, stop_epoch);
        let text = serde_json::to_string(&meta).unwrap_or_else(|_| "{}".into());
        if write_text_atomic(&cap.meta_path, &text).is_err() {
            self.log(1, &format!("failed to write meta job={}", cap.job));
        }
    }

    fn build_meta(&self, cap: &CaptureData, with_stop: bool, stop_epoch: f64) -> Value {
        let mut meta = Map::new();
        meta.insert("version".into(), Value::String(NATIVE_VERSION.into()));
        meta.insert("job".into(), Value::String(cap.job.clone()));
        meta.insert("kind".into(), Value::String(cap.kind.clone()));
        meta.insert("uid".into(), Value::String(cap.entry_uid.clone()));
        meta.insert(
            "raw".into(),
            Value::String(self.env.display_path(&cap.raw_path)),
        );
        meta.insert(
            "log".into(),
            Value::String(self.env.display_path(&self.env.log_path())),
        );
        meta.insert("settings".into(), settings_to_json(&cap.settings));
        meta.insert("started_epoch".into(), json!(cap.started_epoch));
        meta.insert("capture_pid".into(), json!(std::process::id()));
        meta.insert(
            "ended_epoch".into(),
            if cap.ended_epoch > 0.0 {
                json!(cap.ended_epoch)
            } else {
                Value::Null
            },
        );
        meta.insert("tail_sec".into(), json!(cap.settings.tail_sec));
        meta.insert("rep_name".into(), Value::String(cap.rep_name.clone()));
        meta.insert("report".into(), cap.report.clone());
        meta.insert("note".into(), Value::String(cap.note.clone()));
        meta.insert("reason".into(), Value::String(cap.reason.clone()));
        meta.insert(
            "stop_epoch".into(),
            if with_stop {
                json!(stop_epoch)
            } else {
                Value::Null
            },
        );
        meta.insert("audio_note".into(), Value::String(cap.audio_note.clone()));
        meta.insert("offline".into(), Value::Bool(cap.offline));
        meta.insert("matches_started".into(), json!(cap.matches_started));
        meta.insert("matches_ended".into(), json!(cap.matches_ended));
        let reps: Vec<Value> = cap
            .replays
            .iter()
            .map(|att| {
                json!({
                    "rep_name": att.rep_name,
                    "match_index": att.match_index,
                    "offline": att.offline,
                    "saved_epoch": att.saved_epoch,
                    "report": att.report,
                })
            })
            .collect();
        meta.insert("replays".into(), Value::Array(reps));
        Value::Object(meta)
    }

    fn start_capture(
        &mut self,
        job: &str,
        kind: &str,
        settings: &RecorderSettings,
        entry_uid: &str,
        now_epoch: f64,
    ) -> Result<CaptureState, String> {
        let _ = ensure_dir_result(&self.env.work_dir);
        let key = sanitize_job_key(job);
        let seq_part = ((now_epoch * 1000.0) as i64) % 1_000_000;
        if seq_part < 0 {
            // Legacy StartCapture clears outError and returns before filling
            // it, so callers surface an empty error message here.
            return Err(String::new());
        }
        let base = format!("{key}_{seq_part:06}");
        let raw_path = join_path(&self.env.work_dir, &format!("{base}_raw.mkv"));
        let mut meta_os = raw_path.as_os_str().to_os_string();
        meta_os.push(".json");
        let meta_path = PathBuf::from(meta_os);

        let config = CaptureConfig {
            job_id: job.into(),
            kind: kind.into(),
            format: settings.format.clone(),
            encode: settings.encode.clone(),
            crf: i32::from(settings.crf),
            fps: i32::from(settings.fps),
            quality: settings.quality.clone(),
            audio_bitrate: 192_000,
            raw_path: raw_path.clone(),
        };
        let session = match self.backend.start_capture(&config) {
            Ok(session) => session,
            Err(error) => {
                let error = if error.is_empty() {
                    tr(&settings.language, "start.failed_capture").to_owned()
                } else {
                    error
                };
                delete_file_quiet(&raw_path);
                return Err(error);
            }
        };
        let cap = CaptureData::new(
            job, kind, entry_uid, settings, raw_path, meta_path, now_epoch,
        );
        self.write_capture_meta(&cap, false, 0.0);
        Ok(CaptureState {
            data: cap,
            session: Some(session),
        })
    }

    fn start_match_capture(&mut self, job: &str, offline: bool, now_epoch: f64) {
        let settings = self.settings.clone();
        let uid = self.make_entry(job, "match", &settings);
        if let Some(managed) = self.jobs.find_by_uid_mut(&uid) {
            managed.entry.offline = offline;
            managed.entry.matches = 0;
        }
        let mut cap = match self.start_capture(job, "match", &settings, &uid, now_epoch) {
            Ok(cap) => cap,
            Err(error) => {
                let language = self.language();
                if let Some(managed) = self.jobs.find_by_uid_mut(&uid) {
                    managed.entry.status = "failed".into();
                    managed.entry.title = job.into();
                    managed.entry.error = error.clone();
                    managed.entry.finished_epoch = now_unix_double();
                }
                self.last_error = truncate_text(
                    &trf(
                        &language,
                        "start.failed_capture_msg",
                        &[TextArg::Str(&error)],
                    ),
                    MAX_INTERNAL_TEXT,
                );
                self.save_history();
                self.dirty = true;
                self.log(2, &format!("failed to start capture job={job}: {error}"));
                return;
            }
        };
        cap.data.offline = offline;
        self.write_capture_meta(&cap.data, false, 0.0);
        self.log(
            0,
            &format!(
                "capture started job={job} kind=match offline={} profile={} {}fps raw={}",
                if offline { 1 } else { 0 },
                settings.quality,
                settings.fps,
                self.env.display_path(&cap.data.raw_path)
            ),
        );
        self.capture = Some(cap);
        self.dirty = true;
    }

    fn stop_and_finalize_active(&mut self, reason: &str, finish_epoch: f64, discard: bool) {
        let Some(mut cap_state) = self.capture.take() else {
            return;
        };
        let result = cap_state
            .session
            .as_mut()
            .map_or_else(CaptureResult::default, |session| session.stop());
        cap_state.session = None;
        let stop_epoch = if finish_epoch > 0.0 {
            finish_epoch
        } else {
            now_unix_double()
        };
        let language = self.language();
        cap_state.data.reason = reason.into();

        if discard {
            self.jobs.remove_by_uid(&cap_state.data.entry_uid);
            delete_file_quiet(&cap_state.data.raw_path);
            delete_file_quiet(&cap_state.data.meta_path);
            self.log(
                0,
                &format!(
                    "capture discarded job={} reason={reason}",
                    cap_state.data.job
                ),
            );
            self.dirty = true;
            return;
        }

        if !result.audio_ok && !result.audio_error.is_empty() {
            cap_state.data.audio_note = trf(
                &language,
                "note.no_audio",
                &[TextArg::Str(&truncate_text(&result.audio_error, 140))],
            );
        } else if result.audio_ok && !result.audio_only_game {
            cap_state.data.audio_note = tr(&language, "note.audio_default_device").into();
        } else if !result.audio_ok && !result.audio_only_game {
            cap_state.data.audio_note = tr(&language, "note.audio_desktop").into();
        }

        if cap_state.data.ended_epoch <= 0.0 {
            cap_state.data.ended_epoch = stop_epoch;
            cap_state.data.has_ended = true;
        }
        self.write_capture_meta(&cap_state.data, true, stop_epoch);
        if let Some(managed) = self.jobs.find_by_uid_mut(&cap_state.data.entry_uid) {
            managed.entry.status = "finalizing".into();
            if !cap_state.data.note.is_empty() {
                managed.entry.note = cap_state.data.note.clone();
            }
        }
        self.tasks.push_back(FinalizeTask {
            cap: cap_state.data.clone(),
            reason: reason.into(),
            stop_epoch,
            language: language.clone(),
        });
        self.log(
            0,
            &format!(
                "capture stopped job={} reason={reason} raw={}B",
                cap_state.data.job, result.raw_size
            ),
        );
        self.dirty = true;
    }

    pub fn pop_finalize_task(&mut self) -> Option<FinalizeTask> {
        self.tasks.pop_front()
    }

    pub fn clear_finalize_tasks(&mut self) {
        self.tasks.clear();
    }

    pub fn shutdown_active_capture(&mut self) -> bool {
        let had_capture = self.capture.is_some();
        if had_capture {
            self.stop_and_finalize_active("controller shutdown", now_unix_double(), false);
        }
        had_capture
    }

    pub fn log_controller_stopped(&mut self) {
        self.log(0, "controller stopped");
    }

    pub fn log_message(&mut self, level: i32, message: &str) {
        self.log(level, message);
    }

    /// Process one Lua event. Event id dedup/ordering is handled by state apply.
    pub fn handle_event(&mut self, event: &IpcEvent, now_epoch: f64) {
        let kind = match event.kind {
            IpcEventKind::Prepare => "prepare",
            IpcEventKind::Started => "started",
            IpcEventKind::Ended => "ended",
            IpcEventKind::Finish => "finish",
            IpcEventKind::Abort => "abort",
            IpcEventKind::Shutdown => "shutdown",
            IpcEventKind::Unknown => "unknown",
        };
        let mut map = Map::new();
        map.insert("type".into(), Value::String(kind.into()));
        map.insert("job".into(), Value::String(event.job.clone()));
        map.insert("time".into(), json!(event.time));
        map.insert("payload".into(), payload_to_value(&event.payload));
        self.handle_event_value(&Value::Object(map), now_epoch);
    }

    fn handle_event_value(&mut self, ev: &Value, now_epoch: f64) {
        let etype = v_string(ev, "type", "");
        let job_id = v_string(ev, "job", "");
        let ev_time = v_number(ev, "time", 0.0);
        let age = if ev_time > 0.0 {
            now_epoch - ev_time
        } else {
            0.0
        };
        let stale = ev_time > 0.0 && age > EVENT_MAX_AGE_SECONDS;
        let payload = ev
            .get("payload")
            .filter(|value| value.is_object())
            .cloned()
            .unwrap_or_else(|| json!({}));
        self.log(
            0,
            &format!(
                "event {etype} job={job_id} age={age:.2}s stale={}",
                i32::from(stale)
            ),
        );

        match etype.as_str() {
            "prepare" => {
                if stale {
                    return;
                }
                if !self.settings.enabled {
                    self.log(0, "recording disabled in settings; prepare ignored");
                    return;
                }
                let offline = v_bool(&payload, "offline", false);
                if let Some(cap) = self.capture.as_ref() {
                    if cap.data.job == job_id {
                        let changed = offline && !cap.data.offline;
                        if changed {
                            if let Some(cap_mut) = self.capture.as_mut() {
                                cap_mut.data.offline = true;
                            }
                            let data = self.capture.as_ref().expect("capture exists").data.clone();
                            self.write_capture_meta(&data, false, 0.0);
                        }
                        return;
                    }
                    self.stop_and_finalize_active("new series started", now_epoch, false);
                }
                self.start_match_capture(&job_id, offline, now_epoch);
            }
            "started" => {
                let same_job = self
                    .capture
                    .as_ref()
                    .is_some_and(|cap| cap.data.job == job_id);
                if !same_job {
                    return;
                }
                let mut log_data = None;
                let mut data_to_write = None;
                if let Some(cap) = self.capture.as_mut() {
                    cap.data.has_started_event = true;
                    cap.data.started_event_epoch = now_epoch;
                    let match_index = v_int(&payload, "match_index", cap.data.matches_started + 1);
                    if match_index > cap.data.matches_started {
                        cap.data.matches_started = match_index;
                    }
                    log_data = Some((match_index, cap.data.started_epoch));
                    data_to_write = Some(cap.data.clone());
                }
                if let Some(data) = data_to_write {
                    self.write_capture_meta(&data, false, 0.0);
                    if let Some(managed) = self.jobs.find_by_uid_mut(&data.entry_uid) {
                        managed.entry.matches = data.matches_started.max(data.matches_ended);
                    }
                    self.dirty = true;
                    if let Some((match_index, started_epoch)) = log_data {
                        self.log(
                            0,
                            &format!(
                                "match started job={job_id} match={match_index} (capture active for {:.2}s)",
                                now_epoch - started_epoch
                            ),
                        );
                    }
                }
            }
            "ended" => {
                self.handle_ended(&job_id, &payload, now_epoch);
            }
            "finish" => {
                let same_job = self
                    .capture
                    .as_ref()
                    .is_some_and(|cap| cap.data.job == job_id);
                if same_job {
                    let reason = v_string(&payload, "reason", "");
                    let reason = if reason.is_empty() {
                        "series ended".to_owned()
                    } else {
                        reason
                    };
                    self.stop_and_finalize_active(&reason, now_epoch, false);
                }
            }
            "abort" => {
                let same_job = self
                    .capture
                    .as_ref()
                    .is_some_and(|cap| cap.data.job == job_id);
                if same_job {
                    self.stop_and_finalize_active("cancelada", now_epoch, true);
                }
            }
            "shutdown" => {
                let had_capture = self.capture.is_some();
                if let Some(cap) = self.capture.as_mut() {
                    cap.data.note = "game closed during recording".into();
                }
                if had_capture {
                    self.stop_and_finalize_active("jogo fechado", now_epoch, false);
                }
            }
            _ => {}
        }
    }

    fn handle_ended(&mut self, job_id: &str, payload: &Value, now_epoch: f64) {
        let same_job = self
            .capture
            .as_ref()
            .is_some_and(|cap| cap.data.job == job_id);
        if !same_job {
            self.handle_replay_only(job_id, payload, now_epoch);
            return;
        }
        let offline = v_bool(payload, "offline", false);
        let rep_name = v_string(payload, "rep_name", "");
        let mut report_data = None;
        let mut meta_to_write = None;
        if let Some(cap) = self.capture.as_mut() {
            let match_index = v_int(payload, "match_index", cap.data.matches_ended + 1);
            let duplicate = !rep_name.is_empty()
                && cap
                    .data
                    .replays
                    .iter()
                    .any(|attachment| attachment.rep_name == rep_name);
            cap.data.has_ended = true;
            cap.data.ended_epoch = now_epoch;
            cap.data.report = payload.clone();
            cap.data.matches_ended = cap.data.matches_ended.max(match_index);
            if !rep_name.is_empty() && !duplicate {
                cap.data.replays.push(ReplayAttachment {
                    rep_name: rep_name.clone(),
                    report: payload.clone(),
                    match_index,
                    offline,
                    saved_epoch: now_epoch,
                });
                if cap.data.rep_name.is_empty() {
                    cap.data.rep_name = rep_name.clone();
                }
            }
            report_data = Some((match_index, cap.data.replays.len(), cap.data.clone()));
            meta_to_write = Some(cap.data.clone());
        }
        if let Some(data) = meta_to_write {
            self.write_capture_meta(&data, false, 0.0);
            let language = self.language();
            if let Some(managed) = self.jobs.find_by_uid_mut(&data.entry_uid) {
                managed.entry.matches = data.matches_started.max(data.matches_ended);
                let ending = v_string(payload, "ending", "");
                if !ending.is_empty() {
                    managed.entry.ending = ending;
                }
                if let Some(winner) = payload.get("winner").and_then(Value::as_f64) {
                    managed.entry.winner = winner as i32;
                }
                if let Some(chara_name) = payload
                    .get("chara_name")
                    .and_then(Value::as_array)
                    .filter(|names| !names.is_empty())
                {
                    managed.entry.chara_name = chara_name.clone();
                }
                let save_error = v_string(payload, "save_error", "");
                if !save_error.is_empty() && !offline {
                    let message = trf(
                        &language,
                        "note.save_replay_failed",
                        &[TextArg::Str(&save_error)],
                    );
                    if !managed.entry.note.contains(&message) {
                        append_note(&mut managed.entry.note, &message);
                    }
                }
                managed.entry.rep_count = data.replays.len() as i32;
            }
            self.dirty = true;
            if let Some((match_index, total_reps, _)) = report_data {
                self.log(
                    0,
                    &format!(
                        "match ended job={job_id} match={match_index} ending={} rep={} total_reps={total_reps} (session continues)",
                        v_string(payload, "ending", ""),
                        if rep_name.is_empty() {
                            "(none)"
                        } else {
                            &rep_name
                        }
                    ),
                );
            }
        }
    }

    fn handle_replay_only(&mut self, job_id: &str, payload: &Value, now_epoch: f64) {
        let settings = self.settings.clone();
        let language = normalize_language(&settings.language).to_owned();
        let env = self.env.clone();
        let offline = v_bool(payload, "offline", false);
        let rep_name = v_string(payload, "rep_name", "");
        let save_error = v_string(payload, "save_error", "");
        if offline && rep_name.is_empty() {
            return;
        }

        let existing = self.jobs.find_by_job_kind(job_id, "match").map(|managed| {
            (
                managed.uid.clone(),
                managed.entry.status.clone(),
                managed.entry.rep_name.clone(),
                managed.entry.reps.clone(),
                managed.entry.video.clone(),
            )
        });
        if let Some((_, status, entry_rep_name, reps, _)) = &existing {
            if matches!(
                status.as_str(),
                "recording" | "ending" | "finalizing" | "encoding"
            ) {
                self.pending_replays
                    .insert(job_id.to_owned(), payload.clone());
                self.dirty = true;
                self.log(
                    0,
                    &format!("replay-only deferred job={job_id} (active status={status})"),
                );
                return;
            }
            let mut duplicate = !rep_name.is_empty() && *entry_rep_name == rep_name;
            if !duplicate {
                for replay in reps {
                    if !rep_name.is_empty()
                        && replay
                            .get("rep_name")
                            .and_then(Value::as_str)
                            .is_some_and(|existing| existing == rep_name)
                    {
                        duplicate = true;
                        break;
                    }
                }
            }
            if duplicate {
                return;
            }
        }

        let existing_uid = existing.as_ref().map(|(uid, ..)| uid.clone());
        let existing_video = existing.as_ref().and_then(|(_, _, _, _, video)| {
            if video.is_empty() {
                None
            } else {
                Some(env.internal_path(video))
            }
        });
        let has_video = existing_video.is_some();
        let (out_dir, folder_base) = if let Some(video_path) = &existing_video {
            let out_dir_path = dir_name_text(&video_path.to_string_lossy())
                .map_or_else(PathBuf::new, PathBuf::from);
            let folder = base_name_text(&out_dir_path.to_string_lossy());
            (out_dir_path, folder)
        } else {
            let base_out = env.resolve_output_dir(&settings.output_dir);
            let _ = ensure_dir_result(&base_out);
            let folder_base = if rep_name.is_empty() {
                sanitize_stem(job_id)
            } else {
                sanitize_stem(&replay_stem(&rep_name))
            };
            let unique = unique_dir_path(&base_out, &folder_base);
            let _ = ensure_dir_result(&unique);
            (unique, folder_base)
        };

        let uid = if let Some(uid) = existing_uid {
            uid
        } else {
            let uid = self.make_entry(job_id, "match", &settings);
            if let Some(managed) = self.jobs.find_by_uid_mut(&uid) {
                managed.entry.offline = offline;
                managed.entry.title = folder_base.clone();
                managed.entry.folder = env.display_path(&out_dir);
                managed.entry.status = "replay_only".into();
                managed.entry.reps.clear();
            }
            uid
        };

        let mut updated_rep_display: Option<String> = None;
        let final_status;
        let final_error;
        {
            let managed = self.jobs.find_by_uid_mut(&uid).expect("entry exists");
            let entry = &mut managed.entry;
            entry.finished_epoch = now_epoch;
            let p_ending = v_string(payload, "ending", "");
            if !p_ending.is_empty() {
                entry.ending = p_ending.clone();
            }
            if let Some(winner) = payload.get("winner").and_then(Value::as_f64) {
                entry.winner = winner as i32;
            }
            if let Some(chara_name) = payload
                .get("chara_name")
                .and_then(Value::as_array)
                .filter(|names| !names.is_empty())
            {
                entry.chara_name = chara_name.clone();
            }
            if let Some(rep_bytes) = payload.get("rep_bytes").and_then(Value::as_f64) {
                entry.rep_bytes = rep_bytes as i64;
            }

            if !rep_name.is_empty() {
                let wrep = base_name_text(&rep_name);
                let src = join_path(&env.replay_dir, &wrep);
                if file_exists(&src) && file_size(&src) > 0 {
                    let dest = unique_file_path(&out_dir, &wrep);
                    match copy_file_atomic(&src, &dest) {
                        Ok(()) => {
                            let rep_display = env.display_path(&dest);
                            let match_index =
                                v_int(payload, "match_index", (entry.reps.len() + 1) as i32);
                            let mut item = Map::new();
                            item.insert("name".into(), Value::String(wrep));
                            item.insert("path".into(), Value::String(rep_display.clone()));
                            item.insert("rep_name".into(), Value::String(rep_name.clone()));
                            item.insert("match_index".into(), json!(match_index));
                            item.insert("ending".into(), Value::String(p_ending));
                            item.insert("winner".into(), json!(entry.winner));
                            item.insert(
                                "chara_name".into(),
                                Value::Array(entry.chara_name.clone()),
                            );
                            item.insert("rep_bytes".into(), json!(entry.rep_bytes));
                            item.insert("offline".into(), Value::Bool(offline));
                            entry.reps.push(Value::Object(item));
                            entry.rep_count = entry.reps.len() as i32;
                            if entry.rep.is_empty() {
                                entry.rep = rep_display.clone();
                            }
                            if entry.rep_name.is_empty() {
                                entry.rep_name = rep_name.clone();
                            }
                            entry.folder = env.display_path(&out_dir);
                            if entry.title.is_empty() || entry.title == job_id {
                                entry.title = folder_base.clone();
                            }
                            entry.error.clear();
                            if has_video {
                                entry.status = "ok".into();
                                let attached = tr(&language, "note.replay_attached_later");
                                if !entry.note.contains(attached) {
                                    append_note(&mut entry.note, attached);
                                }
                            } else {
                                entry.status = "replay_only".into();
                                entry.note = tr(&language, "note.replay_only_saved").into();
                            }
                            updated_rep_display = Some(rep_display);
                        }
                        Err(error) => {
                            let code = os_error_code(&error);
                            entry.status = if has_video { "partial" } else { "failed" }.into();
                            let message =
                                trf(&language, "err.copy_replay_code", &[TextArg::UInt(code)]);
                            if has_video {
                                append_note(&mut entry.note, &message);
                            } else {
                                entry.error = message;
                            }
                        }
                    }
                } else if has_video {
                    if entry.status != "ok" {
                        entry.status = "partial".into();
                    }
                    let message = if save_error.is_empty() {
                        tr(&language, "err.replay_not_found").to_owned()
                    } else {
                        trf(
                            &language,
                            "err.replay_not_found_detail",
                            &[TextArg::Str(&save_error)],
                        )
                    };
                    if !entry.note.contains(&message) {
                        append_note(&mut entry.note, &message);
                    }
                } else {
                    entry.status = "failed".into();
                    entry.error = tr(&language, "err.replay_not_found").into();
                }
            } else if has_video {
                if entry.status != "ok" {
                    entry.status = "partial".into();
                }
                let message = if save_error.is_empty() {
                    tr(&language, "err.replay_not_saved").to_owned()
                } else {
                    trf(
                        &language,
                        "err.replay_not_saved_detail",
                        &[TextArg::Str(&save_error)],
                    )
                };
                if !entry.note.contains(&message) {
                    append_note(&mut entry.note, &message);
                }
            } else {
                entry.status = "failed".into();
                entry.error = if save_error.is_empty() {
                    tr(&language, "err.replay_not_saved").into()
                } else {
                    save_error
                };
            }
            final_status = entry.status.clone();
            final_error = entry.error.clone();
        }
        self.save_history();
        if final_status == "failed" {
            self.last_error = truncate_text(
                &format!("Replay {job_id}: {final_error}"),
                MAX_INTERNAL_TEXT,
            );
        }
        self.dirty = true;
        let rep_display = updated_rep_display.unwrap_or_else(|| {
            self.jobs
                .find_by_uid(&uid)
                .map(|managed| managed.entry.rep.clone())
                .unwrap_or_default()
        });
        self.log(
            0,
            &format!(
                "replay-only job={job_id} status={final_status} rep={} error={}",
                if rep_display.is_empty() {
                    "-"
                } else {
                    &rep_display
                },
                if final_error.is_empty() {
                    "-"
                } else {
                    &final_error
                }
            ),
        );
    }

    fn apply_settings(&mut self, raw: &Value) {
        if !raw.is_object() {
            return;
        }
        let next = parse_settings_value(raw, &self.settings);
        if next == self.settings {
            return;
        }
        self.settings = next;
        crate::i18n::set_language(&self.settings.language);
        let resolved = self.env.resolve_output_dir(&self.settings.output_dir);
        if resolved != self.output_dir {
            self.output_dir = resolved;
            self.log(
                0,
                &format!(
                    "output folder -> {}",
                    self.env.display_path(&self.output_dir)
                ),
            );
        }
        self.dirty = true;
    }

    pub fn apply_state_value(&mut self, state: &Value, now_epoch: f64) -> StateApply {
        if !state.is_object() {
            return StateApply::Invalid;
        }
        if !is_number(state.get("proto"))
            || state
                .get("proto")
                .and_then(Value::as_f64)
                .map(|value| value as i32)
                != Some(PROTOCOL_VERSION as i32)
        {
            return StateApply::UnsupportedProtocol;
        }
        let session = v_string(state, "session", "");
        if session.is_empty() {
            return StateApply::Accepted;
        }

        let session_changed = session != self.session;
        let previous_session = !self.session.is_empty();
        if session_changed {
            if previous_session {
                self.log(0, &format!("new Lua session {session}"));
                let note = tr(&self.language(), "note.lua_restarted").to_owned();
                let had_capture = self.capture.is_some();
                if let Some(cap) = self.capture.as_mut() {
                    cap.data.note = note;
                }
                if had_capture {
                    self.stop_and_finalize_active("Lua session restarted", now_epoch, false);
                }
            }
            self.session = session;
            self.ack_event = 0;
            self.cmd_seq = 0;
            self.cmd_result = None;
            self.dirty = true;
        }

        if let Some(settings) = state.get("settings").filter(|value| value.is_object()) {
            self.apply_settings(settings);
        }

        let mut pending: Vec<(i64, Value)> = Vec::new();
        if let Some(events) = state.get("events").and_then(Value::as_object) {
            for event in events.values() {
                if !event.is_object() {
                    continue;
                }
                let Some(id) = event.get("id").and_then(Value::as_f64) else {
                    continue;
                };
                let event_id = id as i64;
                if event_id > self.ack_event {
                    pending.push((event_id, event.clone()));
                }
            }
        }
        pending.sort_by_key(|(id, _)| *id);
        for (event_id, event) in pending {
            if event_id <= self.ack_event {
                continue;
            }
            let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.handle_event_value(&event, now_epoch);
            }));
            if handled.is_err() {
                self.log(2, "internal error processing add-on event");
                self.last_error = tr(&self.language(), "err.internal_event").to_owned();
            }
            self.ack_event = self.ack_event.max(event_id);
            self.dirty = true;
        }

        if let Some(cmd) = state.get("cmd").filter(|value| value.is_object()) {
            let seq = v_int64(cmd, "seq", 0);
            if seq > self.cmd_seq && seq > 0 {
                let name = v_string(cmd, "name", "");
                let arg = v_string(cmd, "arg", "");
                let (ok, message) = self.handle_command(&name, &arg, now_epoch);
                self.cmd_seq = seq;
                self.cmd_result = Some(CommandResult {
                    seq,
                    ok,
                    message: message.clone(),
                    at: now_unix_double(),
                });
                self.dirty = true;
                self.log(
                    0,
                    &format!(
                        "command {name} seq={seq} -> ok={} ({message})",
                        i32::from(ok)
                    ),
                );
            }
        }
        StateApply::Accepted
    }

    fn handle_command(&mut self, name: &str, _arg: &str, now_epoch: f64) -> (bool, String) {
        let language = self.language();
        if name == "test" {
            if self.capture.is_some() {
                return (false, tr(&language, "cmd.recording_busy").to_owned());
            }
            let settings = self.settings.clone();
            let job_id = format!(
                "test-{}",
                local_time_stamp(now_epoch as i64, "%Y%m%d-%H%M%S")
            );
            let entry_uid = self.make_entry(&job_id, "test", &settings);
            let cap = match self.start_capture(&job_id, "test", &settings, &entry_uid, now_epoch) {
                Ok(cap) => cap,
                Err(error) => {
                    if let Some(managed) = self.jobs.find_by_uid_mut(&entry_uid) {
                        managed.entry.status = "failed".into();
                        managed.entry.title = tr(&language, "test.title").into();
                        managed.entry.error = error.clone();
                        managed.entry.finished_epoch = now_unix_double();
                    }
                    self.last_error = truncate_text(
                        &trf(&language, "err.test_failed", &[TextArg::Str(&error)]),
                        MAX_INTERNAL_TEXT,
                    );
                    self.save_history();
                    self.dirty = true;
                    return (
                        false,
                        trf(
                            &language,
                            "err.test_failed",
                            &[TextArg::Str(&truncate_text(&error, 120))],
                        ),
                    );
                }
            };
            let mut cap = cap;
            cap.data.has_stop_at = true;
            cap.data.stop_at = now_epoch + TEST_SECONDS;
            self.log(
                0,
                &format!(
                    "capture test started job={job_id} duration={}s raw={}",
                    TEST_SECONDS as i64,
                    self.env.display_path(&cap.data.raw_path)
                ),
            );
            self.capture = Some(cap);
            self.dirty = true;
            return (
                true,
                trf(
                    &language,
                    "cmd.test_started",
                    &[TextArg::Int(TEST_SECONDS as i64)],
                ),
            );
        }
        if name == "open_folder" {
            let out_dir = self.env.resolve_output_dir(&self.settings.output_dir);
            if shell_open_folder(&out_dir) {
                return (
                    true,
                    trf(
                        &language,
                        "cmd.folder_opened",
                        &[TextArg::Str(&self.env.display_path(&out_dir))],
                    ),
                );
            }
            return (false, tr(&language, "cmd.folder_open_failed").to_owned());
        }
        (false, trf(&language, "cmd.unknown", &[TextArg::Str(name)]))
    }

    fn check_capture_timers(&mut self, now_epoch: f64) {
        let Some(cap) = self.capture.as_ref() else {
            return;
        };
        if cap.data.kind == "test" {
            if cap.data.has_stop_at && now_epoch >= cap.data.stop_at {
                self.stop_and_finalize_active("test finished", now_epoch, false);
            }
            return;
        }
        if now_epoch - cap.data.started_epoch > MAX_CAPTURE_SECONDS {
            let note = tr(&self.language(), "note.max_capture_time").to_owned();
            if let Some(cap) = self.capture.as_mut() {
                cap.data.note = note;
            }
            self.stop_and_finalize_active("maximum capture time", now_epoch, false);
            return;
        }
        if !self.session.is_empty()
            && self.last_state_epoch > 0.0
            && (now_epoch - self.last_state_epoch) > STALE_TIMEOUT_SECONDS
        {
            let note = tr(&self.language(), "note.heartbeat_lost").to_owned();
            if let Some(cap) = self.capture.as_mut() {
                cap.data.note = note;
            }
            self.stop_and_finalize_active("heartbeat perdido", now_epoch, false);
            return;
        }
        let fatal = self
            .capture
            .as_ref()
            .and_then(|cap| cap.session.as_ref())
            .filter(|session| session.fatal_failed())
            .map(|session| session.fatal_message());
        if let Some(fatal) = fatal {
            let language = self.language();
            let note = if fatal.is_empty() {
                tr(&language, "note.recording_interrupted").to_owned()
            } else {
                trf(
                    &language,
                    "note.recording_interrupted_detail",
                    &[TextArg::Str(&fatal)],
                )
            };
            if let Some(cap) = self.capture.as_mut() {
                cap.data.note = note;
                if cap.data.ended_epoch <= 0.0 {
                    cap.data.ended_epoch = now_epoch;
                    cap.data.has_ended = true;
                }
            }
            self.stop_and_finalize_active("recording failed", now_epoch, false);
        }
    }

    fn poll_state_file(&mut self, now_epoch: f64) {
        let path = self.env.state_path();
        let Some((size, mtime)) = file_stamp(&path) else {
            return;
        };
        if self.have_state_stamp && size == self.last_state_size && mtime == self.last_state_mtime {
            return;
        }
        let Some(bytes) = read_text_file(&path, 4 * 1024 * 1024) else {
            return;
        };
        let Ok(state) = serde_json::from_slice::<Value>(&bytes) else {
            return;
        };
        if !state.is_object() {
            return;
        }
        let proto_ok = state
            .get("proto")
            .and_then(Value::as_f64)
            .is_some_and(|value| value as i32 == PROTOCOL_VERSION as i32);
        if !proto_ok {
            return;
        }
        self.have_state_stamp = true;
        self.last_state_size = size;
        self.last_state_mtime = mtime;
        self.last_state_epoch = now_epoch;
        let _ = self.apply_state_value(&state, now_epoch);
    }

    /// One controller loop tick. Times are explicit for deterministic tests;
    /// production callers use [`Controller::tick_once`].
    pub fn tick_once_at(&mut self, now_epoch: f64, steady_now: f64) {
        self.poll_state_file(now_epoch);
        if !self.unpaired_scanned
            && (!self.session.is_empty() || (steady_now - self.started_steady) > 3.0)
        {
            self.unpaired_scanned = true;
            self.scan_unpaired_replays();
        }
        self.check_capture_timers(now_epoch);
        if self.dirty || (steady_now - self.last_host_write_mono) >= HOST_JSON_INTERVAL_SECONDS {
            self.write_host_json_at(now_epoch, steady_now);
        }
    }

    pub fn tick_once(&mut self) {
        self.tick_once_at(now_unix_double(), now_steady_seconds());
    }

    // -------- finalization --------

    pub fn begin_finalize(&mut self, task: FinalizeTask) -> FinalizeWork {
        let FinalizeTask {
            mut cap,
            reason,
            stop_epoch: _,
            language: _,
        } = task;
        let mut report = if cap.report.is_object() {
            cap.report.clone()
        } else {
            json!({})
        };
        if cap.kind == "match" {
            if let Some(pending) = self.pending_replays.remove(&cap.job) {
                let pending_rep = v_string(&pending, "rep_name", "");
                let duplicate = !pending_rep.is_empty()
                    && cap
                        .replays
                        .iter()
                        .any(|attachment| attachment.rep_name == pending_rep);
                if !duplicate && (!pending_rep.is_empty() || !v_bool(&pending, "offline", false)) {
                    let match_index = v_int(&pending, "match_index", cap.matches_ended + 1);
                    let attachment = ReplayAttachment {
                        rep_name: pending_rep.clone(),
                        report: pending.clone(),
                        match_index,
                        offline: v_bool(&pending, "offline", false),
                        saved_epoch: now_unix_double(),
                    };
                    cap.matches_ended = cap.matches_ended.max(attachment.match_index);
                    cap.replays.push(attachment);
                    if cap.rep_name.is_empty() && !pending_rep.is_empty() {
                        cap.rep_name = pending_rep;
                    }
                }
                let report_empty = report.as_object().map_or(true, |object| object.is_empty());
                if report_empty {
                    report = pending;
                    cap.report = report.clone();
                }
            }
        }
        FinalizeWork {
            job_id: cap.job.clone(),
            kind: cap.kind.clone(),
            uid: cap.entry_uid.clone(),
            settings: cap.settings.clone(),
            reason,
            language: self.language(),
            env: self.env.clone(),
            report,
            cap,
        }
    }

    pub fn commit_finalize(&mut self, work: FinalizeWork, execution: FinalizeExecution) {
        let report = match execution {
            FinalizeExecution::Deferred => {
                self.log(
                    0,
                    &format!(
                        "finalization deferred job={} (shutting down; raw capture kept)",
                        work.job_id
                    ),
                );
                self.dirty = true;
                return;
            }
            FinalizeExecution::Panicked => {
                self.fail_finalize_internal(&work.job_id, &work.uid);
                return;
            }
            FinalizeExecution::Completed(report) => *report,
        };

        let uid = if self.jobs.find_by_uid(&work.uid).is_some() {
            work.uid.clone()
        } else {
            self.make_entry(&work.job_id, &work.kind, &work.settings)
        };
        let now = now_unix_double();
        let language = self.language();
        let log_line;
        {
            let managed = self.jobs.find_by_uid_mut(&uid).expect("entry exists");
            let entry = &mut managed.entry;
            entry.status = report.status.clone();
            entry.video = report.video_display.clone();
            entry.rep = report.rep_display.clone();
            entry.reps = report.reps_json.clone();
            entry.rep_count = report.reps_json.len() as i32;
            entry.folder = if work.kind == "test" {
                work.env.display_path(&report.base_out_dir)
            } else {
                report.folder_display.clone()
            };
            entry.offline = work.cap.offline;
            entry.matches = work.cap.matches_started.max(work.cap.matches_ended);
            entry.profile = work.settings.quality.clone();
            entry.out_width = report.out_width;
            entry.out_height = report.out_height;
            entry.duration = (report.duration * 1000.0).round() / 1000.0;
            entry.size = report.size;
            entry.format = report.fmt.clone();
            entry.encode = report.encode.clone();
            entry.crf = report.crf;
            entry.finished_epoch = now;
            entry.title = if work.kind == "test" {
                report.base.clone()
            } else {
                report.folder_base.clone()
            };
            entry.error = report.error.clone();
            entry.note = report.note.clone();
            entry.rep_name = work
                .cap
                .replays
                .first()
                .map(|attachment| attachment.rep_name.clone())
                .unwrap_or_default();
            if let Some(rep_bytes) = work.report.get("rep_bytes").and_then(Value::as_f64) {
                entry.rep_bytes = rep_bytes as i64;
            }
            let ending = v_string(&work.report, "ending", "");
            if !ending.is_empty() {
                entry.ending = ending;
            }
            if let Some(winner) = work.report.get("winner").and_then(Value::as_f64) {
                entry.winner = winner as i32;
            }
            if let Some(chara_name) = work
                .report
                .get("chara_name")
                .and_then(Value::as_array)
                .filter(|names| !names.is_empty())
            {
                entry.chara_name = chara_name.clone();
            }
            log_line = Some(format!(
                "finalized job={} kind={} status={} folder={} video={} reps={} dur={:.2}s size={} err={} note={}",
                work.job_id,
                work.kind,
                report.status,
                report.folder_display,
                if report.video_display.is_empty() {
                    "-"
                } else {
                    &report.video_display
                },
                report.reps_json.len(),
                report.duration,
                report.size,
                if report.error.is_empty() {
                    "-"
                } else {
                    &report.error
                },
                if report.note.is_empty() {
                    "-"
                } else {
                    &report.note
                }
            ));
            if report.status == "ok" {
                self.last_error.clear();
            } else if report.status == "failed" {
                self.last_error = truncate_text(
                    &trf(
                        &language,
                        "err.export_failed_job",
                        &[TextArg::Str(&work.job_id), TextArg::Str(&report.error)],
                    ),
                    MAX_INTERNAL_TEXT,
                );
            }
        }
        if let Some(line) = log_line {
            self.log(0, &line);
        }
        self.save_history();
        if report.video_path.is_some() {
            delete_file_quiet(&work.cap.raw_path);
            delete_file_quiet(&work.cap.meta_path);
        } else if file_exists(&work.cap.raw_path) {
            let raw_name = base_name_text(&work.cap.raw_path.to_string_lossy());
            let failed_name = replace_raw_suffix(&raw_name);
            let failed_raw = join_path(&work.env.work_dir, &failed_name);
            if failed_raw != work.cap.raw_path
                && move_file_replace(&work.cap.raw_path, &failed_raw).is_ok()
            {
                self.log(
                    0,
                    &format!(
                        "capture without final video kept for diagnostics: {}",
                        work.env.display_path(&failed_raw)
                    ),
                );
            }
        }
        self.dirty = true;
    }

    pub fn run_finalize_task(&mut self, task: FinalizeTask, cancel: &AtomicBool) {
        let work = self.begin_finalize(task);
        let backend = Arc::clone(&self.backend);
        let execution = execute_finalize(&work, backend.as_ref(), cancel);
        self.commit_finalize(work, execution);
    }

    /// Legacy WorkerLoop catch-block behavior for a panicked finalization.
    pub fn fail_finalize_internal(&mut self, job_id: &str, uid: &str) {
        self.log(
            2,
            &format!("internal error during finalization job={job_id}"),
        );
        if let Some(managed) = self.jobs.find_by_uid_mut(uid) {
            managed.entry.status = "failed".into();
            managed.entry.error = "internal error during finalization".into();
            managed.entry.finished_epoch = now_unix_double();
        }
        self.last_error = "internal error during finalization".into();
        self.save_history();
        self.dirty = true;
    }

    // -------- recovery --------

    fn recover_pending(&mut self) {
        let _ = ensure_dir_result(&self.env.work_dir);
        let mut names = list_files(&self.env.work_dir, "*_raw.mkv");
        names.sort();
        let current = self.settings.clone();
        let now = now_unix_double();
        for name in names {
            let raw = join_path(&self.env.work_dir, &name);
            if !file_exists(&raw) {
                continue;
            }
            let mut meta_os = raw.as_os_str().to_os_string();
            meta_os.push(".json");
            let meta_path = PathBuf::from(meta_os);
            let size = file_size(&raw);
            if size < 20_000 {
                delete_file_quiet(&raw);
                delete_file_quiet(&meta_path);
                continue;
            }
            let mut meta_valid = false;
            let mut meta = Value::Null;
            if let Some(bytes) = read_text_file(&meta_path, 4 * 1024 * 1024) {
                if let Ok(parsed) = serde_json::from_slice::<Value>(&bytes) {
                    if parsed.is_object() {
                        meta = parsed;
                        meta_valid = true;
                    }
                }
            }
            let mut derived_job = crate::platform::stem_name(&name).to_owned();
            if derived_job.len() > 4 && derived_job.ends_with("_raw") {
                derived_job.truncate(derived_job.len() - 4);
            }
            if !meta_valid {
                let mut map = Map::new();
                map.insert("job".into(), Value::String(derived_job.clone()));
                map.insert("kind".into(), Value::String("match".into()));
                map.insert("settings".into(), settings_to_json(&current));
                map.insert("raw".into(), Value::String(self.env.display_path(&raw)));
                map.insert("rep_name".into(), Value::String(String::new()));
                map.insert("report".into(), json!({}));
                meta = Value::Object(map);
                let text = serde_json::to_string(&meta).unwrap_or_else(|_| "{}".into());
                let _ = write_text_atomic(&meta_path, &text);
            }
            let settings = match meta.get("settings").filter(|value| value.is_object()) {
                Some(raw_settings) => parse_settings_value(raw_settings, &current),
                None => current.clone(),
            };
            let mut kind = v_string(&meta, "kind", "match");
            if kind != "match" && kind != "test" {
                kind = "match".into();
            }
            let mut job_id = v_string(&meta, "job", "");
            if job_id.is_empty() {
                job_id = derived_job;
            }
            let has_ended = is_number(meta.get("ended_epoch"));
            // Legacy recovery uses the process language (the controller's
            // current language), not a language stored in the meta file.
            let language = self.language();
            let interruption_note = tr(&language, "note.recording_interrupted").to_owned();

            let uid = self.make_entry(&job_id, &kind, &settings);
            if let Some(managed) = self.jobs.find_by_uid_mut(&uid) {
                managed.entry.status = "finalizing".into();
                managed.entry.note = if has_ended {
                    String::new()
                } else {
                    interruption_note
                };
            }
            let entry_note = self
                .jobs
                .find_by_uid(&uid)
                .map(|managed| managed.entry.note.clone())
                .unwrap_or_default();
            let mut cap = CaptureData::new(
                &job_id,
                &kind,
                &uid,
                &settings,
                raw.clone(),
                meta_path,
                v_number(&meta, "started_epoch", 0.0),
            );
            if cap.started_epoch <= 0.0 {
                cap.started_epoch = file_mtime_epoch(&raw);
            }
            if has_ended {
                cap.has_ended = true;
                cap.ended_epoch = v_number(&meta, "ended_epoch", 0.0);
            }
            if let Some(report) = meta.get("report").filter(|value| value.is_object()) {
                cap.report = report.clone();
            }
            cap.rep_name = v_string(&meta, "rep_name", "");
            cap.audio_note = v_string(&meta, "audio_note", "");
            cap.offline = v_bool(&meta, "offline", false);
            cap.matches_started = v_int(&meta, "matches_started", 0);
            cap.matches_ended = v_int(&meta, "matches_ended", 0);
            if let Some(replays) = meta.get("replays").and_then(Value::as_array) {
                for replay in replays {
                    if !replay.is_object() {
                        continue;
                    }
                    let mut attachment = ReplayAttachment {
                        rep_name: v_string(replay, "rep_name", ""),
                        report: json!({}),
                        match_index: v_int(replay, "match_index", (cap.replays.len() + 1) as i32),
                        offline: v_bool(replay, "offline", false),
                        saved_epoch: v_number(replay, "saved_epoch", 0.0),
                    };
                    if let Some(report) = replay.get("report").filter(|value| value.is_object()) {
                        attachment.report = report.clone();
                    }
                    cap.replays.push(attachment);
                }
            }
            if cap.rep_name.is_empty() && !cap.replays.is_empty() {
                cap.rep_name = cap.replays.first().expect("not empty").rep_name.clone();
            }
            if let Some(managed) = self.jobs.find_by_uid_mut(&uid) {
                managed.entry.offline = cap.offline;
                managed.entry.matches = cap.matches_started.max(cap.matches_ended);
                managed.entry.rep_count = cap.replays.len() as i32;
                managed.entry.profile = settings.quality.clone();
            }
            cap.note = entry_note;
            cap.reason = "recovered".into();
            self.tasks.push_back(FinalizeTask {
                cap,
                reason: "recovered".into(),
                stop_epoch: now,
                language,
            });
            self.log(
                0,
                &format!("recovery: finalization queued for {name} job={job_id}"),
            );
        }
    }

    fn scan_unpaired_replays(&mut self) {
        let replay_dir = self.env.replay_dir.clone();
        if !is_dir(&replay_dir) {
            return;
        }
        let mut files = list_files(&replay_dir, "*_MR-*.rep");
        if files.is_empty() {
            return;
        }
        files.sort_by(|a, b| {
            let left = file_mtime_epoch(&join_path(&replay_dir, a));
            let right = file_mtime_epoch(&join_path(&replay_dir, b));
            left.total_cmp(&right)
        });
        let settings = self.settings.clone();
        let out_dir = self.env.resolve_output_dir(&settings.output_dir);
        let language = self.language();
        for file_name in files {
            let path = join_path(&replay_dir, &file_name);
            let known = self.jobs.entries().iter().any(|managed| {
                let entry = &managed.entry;
                if entry.rep_name == file_name
                    || (!entry.rep.is_empty() && base_name_text(&entry.rep) == file_name)
                {
                    return true;
                }
                entry.reps.iter().any(|replay| {
                    let name = replay
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let rep_name = replay
                        .get("rep_name")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    name == file_name || base_name_text(rep_name) == file_name
                })
            });
            if known {
                continue;
            }
            if !file_exists(&path) || file_size(&path) == 0 {
                continue;
            }
            let job_id = extract_mr_job_id(&file_name)
                .unwrap_or_else(|| crate::platform::stem_name(&file_name).to_owned());
            let uid = self.make_entry(&job_id, "match", &settings);
            let stem = sanitize_stem(crate::platform::stem_name(&file_name));
            if let Some(managed) = self.jobs.find_by_uid_mut(&uid) {
                managed.entry.rep_name = file_name.clone();
            }
            let session_dir = unique_dir_path(&out_dir, &stem);
            let status;
            let log_target;
            match ensure_dir_result(&session_dir) {
                Err(code) => {
                    let message = trf(
                        &language,
                        "err.create_replay_folder",
                        &[TextArg::UInt(code)],
                    );
                    if let Some(managed) = self.jobs.find_by_uid_mut(&uid) {
                        managed.entry.status = "failed".into();
                        managed.entry.title = stem.clone();
                        managed.entry.error = message.clone();
                    }
                    status = "failed";
                    log_target = message;
                }
                Ok(()) => {
                    let dest = unique_file_path(&session_dir, &file_name);
                    match copy_file_atomic(&path, &dest) {
                        Ok(()) => {
                            let rep_display = self.env.display_path(&dest);
                            let folder_display = self.env.display_path(&session_dir);
                            let item = json!({
                                "name": base_name_text(&dest.to_string_lossy()),
                                "path": rep_display,
                                "rep_name": file_name,
                                "match_index": 1,
                                "rep_bytes": file_size(&dest) as i64,
                                "offline": false,
                            });
                            if let Some(managed) = self.jobs.find_by_uid_mut(&uid) {
                                let entry = &mut managed.entry;
                                entry.status = "replay_only".into();
                                entry.rep = rep_display.clone();
                                entry.folder = folder_display;
                                entry.title = stem.clone();
                                entry.matches = 1;
                                entry.rep_count = 1;
                                entry.reps.push(item);
                                entry.note = tr(&language, "note.replay_recovered").into();
                            }
                            status = "replay_only";
                            log_target = rep_display;
                        }
                        Err(error) => {
                            let code = os_error_code(&error);
                            let message =
                                trf(&language, "err.copy_replay_code", &[TextArg::UInt(code)]);
                            if let Some(managed) = self.jobs.find_by_uid_mut(&uid) {
                                managed.entry.status = "failed".into();
                                managed.entry.title = stem.clone();
                                managed.entry.error = message.clone();
                            }
                            status = "failed";
                            log_target = message;
                        }
                    }
                }
            }
            let finished = now_unix_double();
            if let Some(managed) = self.jobs.find_by_uid_mut(&uid) {
                managed.entry.finished_epoch = finished;
            }
            self.dirty = true;
            self.log(
                0,
                &format!(
                    "orphan replay imported: {file_name} -> {} (status={status})",
                    log_target
                ),
            );
        }
        self.save_history();
    }

    // -------- host.json --------

    pub fn build_host_json(&self, now_epoch: f64, steady_now: f64) -> HostState {
        let language = self.language();
        let jobs_out: Vec<JobSummary> = self
            .jobs
            .latest(MAX_JOBS_IN_HOST_JSON)
            .into_iter()
            .map(|entry| JobSummary {
                job: entry.job,
                kind: entry.kind,
                status: entry.status,
                title: entry.title,
                video: entry.video,
                rep: entry.rep,
                duration: entry.duration,
                size: entry.size,
                format: entry.format,
                encode: entry.encode,
                crf: entry.crf,
                created_epoch: entry.created_epoch,
                finished_epoch: entry.finished_epoch,
                ending: entry.ending,
                winner: entry.winner,
                chara_name: entry.chara_name,
                error: entry.error,
                note: entry.note,
                rep_name: entry.rep_name,
                rep_bytes: entry.rep_bytes,
                offline: entry.offline,
                matches: entry.matches,
                rep_count: entry.rep_count,
                reps: entry.reps,
                folder: entry.folder,
                profile: entry.profile,
                out_width: entry.out_width,
                out_height: entry.out_height,
            })
            .collect();

        let mut state = "idle".to_owned();
        let mut status_text = tr(&language, "status.waiting").to_owned();
        let mut detail = String::new();
        let mut active_job = None;
        let mut elapsed = 0.0;
        let mut active_matches = 0;
        let mut active_reps = 0;
        let mut active_offline = false;
        if let Some(capture) = self.capture.as_ref() {
            let cap = &capture.data;
            active_job = Some(cap.job.clone());
            elapsed = (now_epoch - cap.started_epoch).max(0.0);
            active_matches = cap.matches_started.max(cap.matches_ended);
            active_reps = cap.replays.len() as i32;
            active_offline = cap.offline;
            if cap.kind == "test" {
                state = "test".into();
                status_text = tr(&language, "status.test").into();
                let remaining = if cap.has_stop_at {
                    (cap.stop_at - now_epoch).max(0.0)
                } else {
                    0.0
                };
                detail = trf(&language, "status.remaining", &[TextArg::Float1(remaining)]);
            } else {
                state = "capturing".into();
                status_text = if active_offline {
                    tr(&language, "status.recording_offline").into()
                } else {
                    tr(&language, "status.recording_online").into()
                };
                if active_matches > 0 {
                    detail = trf(
                        &language,
                        "status.match_replays",
                        &[
                            TextArg::Int(i64::from(active_matches)),
                            TextArg::Int(i64::from(active_reps)),
                        ],
                    );
                } else {
                    detail = format!("Job {}", cap.job);
                }
            }
        } else {
            let pending =
                self.jobs.entries().iter().any(|managed| {
                    matches!(managed.entry.status.as_str(), "finalizing" | "encoding")
                });
            if pending {
                state = "encoding".into();
                status_text = tr(&language, "status.exporting").into();
            }
        }

        let host_config = HostConfig {
            geometry: "backbuffer".into(),
            offset: "0,0".into(),
            audio: if self.env.is_wine {
                tr(&language, "hostconfig.audio_wine").into()
            } else {
                tr(&language, "hostconfig.audio_wasapi").into()
            },
            audio_only_game: true,
            audio_fallback: tr(&language, "hostconfig.audio_fallback").into(),
            encoder: tr(&language, "hostconfig.encoder").into(),
        };

        HostState {
            proto: PROTOCOL_VERSION,
            host_pid: std::process::id(),
            host_version: NATIVE_VERSION.into(),
            updated_epoch: now_epoch,
            updated_mono: steady_now,
            lua_session: self.session.clone(),
            ack_event: self.ack_event,
            cmd_seq: self.cmd_seq,
            cmd_result: self.cmd_result.clone(),
            state,
            status_text,
            detail,
            active_job,
            capture_elapsed: elapsed,
            active_matches,
            active_reps,
            active_offline,
            output_dir: self.env.display_path(&self.output_dir),
            jobs: jobs_out,
            last_error: self.last_error.clone(),
            host_config,
        }
    }

    pub fn write_host_json_at(&mut self, now_epoch: f64, steady_now: f64) {
        self.dirty = false;
        let host = self.build_host_json(now_epoch, steady_now);
        self.last_host_write_mono = steady_now;
        let text = match serde_json::to_string(&host) {
            Ok(text) => text,
            Err(_) => return,
        };
        if write_text_atomic(&self.env.host_path(), &text).is_err()
            && (steady_now - self.last_host_fail_mono) >= 5.0
        {
            self.last_host_fail_mono = steady_now;
            self.log(
                1,
                &format!(
                    "failed to write host.json; retrying in {:.1}s",
                    HOST_JSON_INTERVAL_SECONDS
                ),
            );
        }
    }

    pub fn write_host_json_now(&mut self) {
        self.write_host_json_at(now_unix_double(), now_steady_seconds());
    }
}

/// Execute finalization media work outside the controller lock.
pub fn execute_finalize(
    work: &FinalizeWork,
    backend: &dyn MediaBackend,
    cancel: &AtomicBool,
) -> FinalizeExecution {
    let cap = &work.cap;
    let settings = &work.settings;
    let language = &work.language;
    let env = &work.env;

    let mut notes: Vec<String> = Vec::new();
    if !cap.audio_note.is_empty() {
        notes.push(cap.audio_note.clone());
    }
    if !cap.note.is_empty() {
        notes.push(cap.note.clone());
    }
    if work.reason == "recovered" {
        notes.push(tr(language, "note.recovered").to_owned());
    }

    let mut error = String::new();
    let mut video_path: Option<PathBuf> = None;
    let mut rep_paths: Vec<PathBuf> = Vec::new();
    let mut reps_json: Vec<Value> = Vec::new();
    let mut duration = 0.0;
    let mut size = 0;
    let mut out_width = 0;
    let mut out_height = 0;
    let fmt = if settings.format == "mkv" {
        "mkv"
    } else {
        "mp4"
    }
    .to_owned();
    let encode = if settings.encode == "encode" {
        "encode"
    } else {
        "copy"
    }
    .to_owned();
    let crf = i32::from(settings.crf).clamp(14, 32);

    let base_out_dir = env.resolve_output_dir(&settings.output_dir);
    let mut out_dir_ok = match ensure_dir_result(&base_out_dir) {
        Ok(()) => true,
        Err(code) => {
            error = trf(language, "err.create_output_folder", &[TextArg::UInt(code)]);
            false
        }
    };

    let mut session_dir = base_out_dir.clone();
    let folder_base;
    if work.kind == "test" {
        folder_base = format!(
            "capture_test_{}",
            local_time_stamp(cap.started_epoch as i64, "%Y%m%d-%H%M%S")
        );
    } else {
        let mut stem = String::new();
        for attachment in &cap.replays {
            if !attachment.rep_name.is_empty() {
                stem = replay_stem(&attachment.rep_name);
                break;
            }
        }
        if stem.is_empty() {
            stem = format!("UNI2_{}", work.job_id);
        }
        folder_base = sanitize_stem(&stem);
        if out_dir_ok {
            session_dir = unique_dir_path(&base_out_dir, &folder_base);
            if let Err(code) = ensure_dir_result(&session_dir) {
                if error.is_empty() {
                    error = trf(
                        language,
                        "err.create_recording_folder",
                        &[TextArg::UInt(code)],
                    );
                }
                out_dir_ok = false;
            }
        }
    }
    let sanitized = sanitize_stem(&folder_base);
    let base = if out_dir_ok {
        unique_output_base(&session_dir, &sanitized, &fmt)
    } else {
        sanitized
    };

    let raw_info = backend.probe_media(&cap.raw_path);
    let mut raw_ok = raw_info.valid;
    if !raw_ok || !raw_info.has_video {
        if error.is_empty() {
            error = tr(language, "err.invalid_capture").to_owned();
        }
        raw_ok = false;
    } else if raw_info.duration < 0.4 {
        if error.is_empty() {
            error = tr(language, "err.capture_too_short").to_owned();
        }
        raw_ok = false;
    }

    if raw_ok && error.is_empty() {
        let part_name = format!(
            ".{base}.{}.{}.part.{fmt}",
            std::process::id(),
            platform::current_thread_id()
        );
        let part_path = join_path(&session_dir, &part_name);
        let final_video = join_path(&session_dir, &format!("{base}.{fmt}"));
        let remux_result =
            backend.remux_media(&cap.raw_path, &part_path, &fmt, &encode, crf, cancel);
        if cancel.load(Ordering::Relaxed) {
            delete_file_quiet(&part_path);
            return FinalizeExecution::Deferred;
        }
        match remux_result {
            Err(remux_error) => {
                let detail = if remux_error.is_empty() {
                    tr(language, "err.unknown").to_owned()
                } else {
                    remux_error
                };
                error = trf(language, "err.export_video", &[TextArg::Str(&detail)]);
                delete_file_quiet(&part_path);
            }
            Ok(()) => {
                if !file_exists(&part_path) || file_size(&part_path) < 1000 {
                    error = tr(language, "err.final_file_missing").to_owned();
                    delete_file_quiet(&part_path);
                } else {
                    let out_info = backend.probe_media(&part_path);
                    if !out_info.valid || !out_info.has_video || out_info.duration < 0.3 {
                        error = tr(language, "err.final_video_invalid").to_owned();
                        delete_file_quiet(&part_path);
                    } else {
                        match move_file_replace(&part_path, &final_video) {
                            Err(move_error) => {
                                error = trf(
                                    language,
                                    "err.move_final_video",
                                    &[TextArg::UInt(os_error_code(&move_error))],
                                );
                                delete_file_quiet(&part_path);
                            }
                            Ok(()) => {
                                video_path = Some(final_video.clone());
                                duration = out_info.duration;
                                size = file_size(&final_video) as i64;
                                out_width = out_info.width;
                                out_height = out_info.height;
                                if !out_info.has_audio {
                                    notes.push(tr(language, "note.no_audio_track").to_owned());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if out_width <= 0 && raw_ok {
        out_width = raw_info.width;
        out_height = raw_info.height;
    }

    let mut replay_problem = false;
    if work.kind == "match" && out_dir_ok {
        for attachment in &cap.replays {
            let is_offline = attachment.offline;
            let save_error = v_string(&attachment.report, "save_error", "");
            if !attachment.rep_name.is_empty() {
                let wrep = base_name_text(&attachment.rep_name);
                let src = join_path(&env.replay_dir, &wrep);
                if file_exists(&src) && file_size(&src) > 0 {
                    let dest = unique_file_path(&session_dir, &wrep);
                    match copy_file_atomic(&src, &dest) {
                        Ok(()) => {
                            rep_paths.push(dest.clone());
                            let mut item = Map::new();
                            item.insert("name".into(), Value::String(wrep));
                            item.insert("path".into(), Value::String(env.display_path(&dest)));
                            item.insert(
                                "rep_name".into(),
                                Value::String(attachment.rep_name.clone()),
                            );
                            item.insert(
                                "match_index".into(),
                                json!(if attachment.match_index > 0 {
                                    attachment.match_index
                                } else {
                                    (reps_json.len() + 1) as i32
                                }),
                            );
                            item.insert(
                                "ending".into(),
                                Value::String(v_string(&attachment.report, "ending", "")),
                            );
                            item.insert(
                                "winner".into(),
                                json!(v_int(&attachment.report, "winner", -1)),
                            );
                            if let Some(chara_name) = attachment
                                .report
                                .get("chara_name")
                                .and_then(Value::as_array)
                            {
                                item.insert("chara_name".into(), Value::Array(chara_name.clone()));
                            }
                            if let Some(rep_bytes) =
                                attachment.report.get("rep_bytes").and_then(Value::as_f64)
                            {
                                item.insert("rep_bytes".into(), json!(rep_bytes as i64));
                            }
                            item.insert("offline".into(), Value::Bool(is_offline));
                            reps_json.push(Value::Object(item));
                        }
                        Err(copy_error) => {
                            replay_problem = true;
                            notes.push(trf(
                                language,
                                "err.copy_replay_named",
                                &[
                                    TextArg::Str(&wrep),
                                    TextArg::UInt(os_error_code(&copy_error)),
                                ],
                            ));
                        }
                    }
                } else {
                    replay_problem = true;
                    let inner = if save_error.is_empty() {
                        wrep
                    } else {
                        format!("{wrep}; {save_error}")
                    };
                    notes.push(trf(
                        language,
                        "err.replay_not_found_detail",
                        &[TextArg::Str(&inner)],
                    ));
                }
            } else if !is_offline {
                replay_problem = true;
                notes.push(if save_error.is_empty() {
                    tr(language, "err.replay_not_saved").to_owned()
                } else {
                    trf(
                        language,
                        "err.replay_not_saved_detail",
                        &[TextArg::Str(&save_error)],
                    )
                });
            }
        }
        if !cap.offline && cap.matches_ended > 0 && reps_json.is_empty() && !replay_problem {
            replay_problem = true;
            notes.push(tr(language, "note.no_replay_copied").to_owned());
        }
    }

    let final_status;
    if work.kind == "match" {
        if cap.offline {
            final_status = if video_path.is_some() {
                "ok"
            } else if !rep_paths.is_empty() {
                "partial"
            } else {
                "failed"
            };
        } else if video_path.is_some() && !rep_paths.is_empty() && !replay_problem {
            final_status = "ok";
        } else if video_path.is_some() || !rep_paths.is_empty() {
            final_status = "partial";
        } else {
            final_status = "failed";
        }
        if final_status == "partial"
            && video_path.is_some()
            && rep_paths.is_empty()
            && cap.matches_ended == 0
            && error.is_empty()
        {
            notes.push(tr(language, "note.no_match_ended").to_owned());
        }
    } else {
        final_status = if video_path.is_some() { "ok" } else { "failed" };
    }

    if final_status == "failed" && error.is_empty() {
        if !notes.is_empty() {
            error = notes.remove(0);
        } else {
            error = tr(language, "err.export_failed").to_owned();
        }
    }
    let mut unique_notes: Vec<String> = Vec::new();
    for note in notes {
        add_note_unique(&mut unique_notes, &note);
    }
    let note_text = unique_notes.join("; ");

    let video_display = video_path
        .as_ref()
        .map(|path| env.display_path(path))
        .unwrap_or_default();
    let folder_display = env.display_path(&session_dir);
    let rep_display = rep_paths
        .first()
        .map(|path| env.display_path(path))
        .unwrap_or_default();
    FinalizeExecution::Completed(Box::new(FinalizeReport {
        status: final_status.to_owned(),
        video_path,
        video_display,
        rep_display,
        reps_json,
        folder_base,
        base,
        base_out_dir,
        folder_display,
        duration,
        size,
        out_width,
        out_height,
        fmt,
        encode,
        crf,
        error,
        note: note_text,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::MediaInfo;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex;

    struct FakeInner {
        started: Mutex<Vec<CaptureConfig>>,
        start_error: Mutex<Option<String>>,
        stop_result: Mutex<CaptureResult>,
        fatal: Mutex<Option<String>>,
        remux_error: Mutex<Option<String>>,
        probe_overrides: Mutex<HashMap<PathBuf, MediaInfo>>,
    }

    #[derive(Clone)]
    struct FakeBackend {
        inner: Arc<FakeInner>,
    }

    impl FakeBackend {
        fn new() -> Self {
            Self {
                inner: Arc::new(FakeInner {
                    started: Mutex::new(Vec::new()),
                    start_error: Mutex::new(None),
                    stop_result: Mutex::new(CaptureResult {
                        raw_exists: true,
                        audio_ok: true,
                        audio_only_game: true,
                        video_encoded: true,
                        audio_encoded: true,
                        raw_size: 4096,
                        src_width: 1280,
                        src_height: 720,
                        out_width: 1280,
                        out_height: 720,
                        frames_captured: 60,
                        frames_encoded: 60,
                        audio_packets: 10,
                        audio_desc: "fake".into(),
                        ..CaptureResult::default()
                    }),
                    fatal: Mutex::new(None),
                    remux_error: Mutex::new(None),
                    probe_overrides: Mutex::new(HashMap::new()),
                }),
            }
        }

        fn set_start_error(&self, message: &str) {
            *self.inner.start_error.lock().unwrap() = Some(message.into());
        }

        fn set_stop_result(&self, result: CaptureResult) {
            *self.inner.stop_result.lock().unwrap() = result;
        }

        fn set_fatal(&self, message: Option<&str>) {
            *self.inner.fatal.lock().unwrap() = message.map(str::to_owned);
        }

        fn set_remux_error(&self, message: &str) {
            *self.inner.remux_error.lock().unwrap() = Some(message.into());
        }

        fn set_probe(&self, path: &Path, info: MediaInfo) {
            self.inner
                .probe_overrides
                .lock()
                .unwrap()
                .insert(path.to_path_buf(), info);
        }

        fn started_configs(&self) -> Vec<CaptureConfig> {
            self.inner.started.lock().unwrap().clone()
        }
    }

    struct FakeSession {
        inner: Arc<FakeInner>,
        raw_path: PathBuf,
    }

    impl CaptureSession for FakeSession {
        fn stop(&mut self) -> CaptureResult {
            let mut result = self.inner.stop_result.lock().unwrap().clone();
            if result.raw_exists && self.raw_path.exists() {
                result.raw_size = file_size(&self.raw_path);
            }
            result
        }

        fn fatal_failed(&self) -> bool {
            self.inner.fatal.lock().unwrap().is_some()
        }

        fn fatal_message(&self) -> String {
            self.inner.fatal.lock().unwrap().clone().unwrap_or_default()
        }
    }

    impl MediaBackend for FakeBackend {
        fn start_capture(&self, config: &CaptureConfig) -> Result<Box<dyn CaptureSession>, String> {
            if let Some(error) = self.inner.start_error.lock().unwrap().clone() {
                return Err(error);
            }
            self.inner.started.lock().unwrap().push(config.clone());
            if let Some(parent) = config.raw_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::write(&config.raw_path, vec![7u8; 4096]).unwrap();
            Ok(Box::new(FakeSession {
                inner: Arc::clone(&self.inner),
                raw_path: config.raw_path.clone(),
            }))
        }

        fn probe_media(&self, path: &Path) -> MediaInfo {
            if let Some(info) = self.inner.probe_overrides.lock().unwrap().get(path) {
                return info.clone();
            }
            if !path.exists() {
                return MediaInfo::default();
            }
            MediaInfo {
                valid: true,
                has_video: true,
                has_audio: true,
                has_duration: true,
                duration: 5.5,
                width: 1280,
                height: 720,
            }
        }

        fn remux_media(
            &self,
            _src: &Path,
            dst: &Path,
            _format: &str,
            _encode: &str,
            _crf: i32,
            _cancel: &AtomicBool,
        ) -> Result<(), String> {
            if let Some(error) = self.inner.remux_error.lock().unwrap().clone() {
                return Err(error);
            }
            fs::write(dst, vec![9u8; 2048]).map_err(|error| error.to_string())
        }
    }

    struct TempEnv {
        root: PathBuf,
        env: PlatformEnv,
    }

    impl TempEnv {
        fn new() -> Self {
            static SERIAL: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "match-recorder-controller-{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            let addon = root.join("addon");
            let replay = root.join("Replays");
            let home = root.join("home");
            let videos = home.join("Videos");
            let env = PlatformEnv::with_dirs(addon, replay, false, String::new(), home, videos);
            Self { root, env }
        }
    }

    impl Drop for TempEnv {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn controller(temp: &TempEnv, backend: &FakeBackend, now: f64, steady: f64) -> Controller {
        let mut controller = Controller::new(temp.env.clone(), Arc::new(backend.clone()));
        controller.initialize(now, steady);
        controller
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_event(
        controller: &mut Controller,
        session: &str,
        id: i64,
        etype: &str,
        job: &str,
        event_time: f64,
        payload: Value,
        now: f64,
    ) {
        let state = json!({
            "proto": 1,
            "session": session,
            "events": {
                id.to_string(): {
                    "id": id,
                    "type": etype,
                    "job": job,
                    "time": event_time,
                    "payload": payload,
                }
            }
        });
        assert_eq!(
            controller.apply_state_value(&state, now),
            StateApply::Accepted
        );
    }

    fn apply_command(controller: &mut Controller, session: &str, seq: i64, name: &str, now: f64) {
        let state = json!({
            "proto": 1,
            "session": session,
            "cmd": {"seq": seq, "name": name, "arg": ""}
        });
        assert_eq!(
            controller.apply_state_value(&state, now),
            StateApply::Accepted
        );
    }

    fn run_task(controller: &mut Controller, cancel: bool) -> Option<FinalizeTask> {
        let task = controller.pop_finalize_task()?;
        controller.run_finalize_task(task.clone(), &AtomicBool::new(cancel));
        Some(task)
    }

    fn read_json(path: &Path) -> Value {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn prepare_capture_handles_staleness_offline_upgrade_started_and_busy_command() {
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);

        assert_eq!(ctrl.last_state_epoch(), 0.0);
        // Stale prepare events (> 8s) are acknowledged but never start capture.
        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "stale-series",
            991.0,
            json!({"offline": false}),
            1000.0,
        );
        assert!(ctrl.capture().is_none());
        assert_eq!(ctrl.ack_event(), 1);
        assert!(backend.started_configs().is_empty());

        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "prepare",
            "series-a",
            999.0,
            json!({"offline": false}),
            1000.0,
        );
        let capture = ctrl.capture().expect("capture active").clone();
        assert_eq!(capture.job, "series-a");
        assert_eq!(capture.kind, "match");
        assert!(!capture.offline);
        let configs = backend.started_configs();
        assert_eq!(configs.len(), 1);
        assert_eq!(configs[0].job_id, "series-a");
        assert_eq!(configs[0].kind, "match");
        assert_eq!(configs[0].format, "mp4");
        assert_eq!(configs[0].encode, "copy");
        assert_eq!(configs[0].crf, 20);
        assert_eq!(configs[0].fps, 60);
        assert_eq!(configs[0].quality, "leve");
        assert_eq!(configs[0].audio_bitrate, 192_000);
        let raw_name = capture.raw_path.file_name().unwrap().to_string_lossy();
        assert!(raw_name.starts_with("series-a_"));
        assert!(raw_name.ends_with("_raw.mkv"));
        assert!(capture.raw_path.exists());
        let meta = read_json(&capture.meta_path);
        assert_eq!(meta["version"], NATIVE_VERSION);
        assert_eq!(meta["job"], "series-a");
        assert_eq!(meta["uid"], capture.entry_uid);
        assert_eq!(meta["offline"], false);
        assert!(meta["ended_epoch"].is_null());
        assert_eq!(meta["settings"]["format"], "mp4");
        assert_eq!(ctrl.jobs().entries().len(), 1);
        assert_eq!(ctrl.jobs().entries()[0].entry.status, "recording");

        // Same-job prepare upgrades offline and does not create another entry.
        apply_event(
            &mut ctrl,
            "sess-1",
            3,
            "prepare",
            "series-a",
            1000.4,
            json!({"offline": true}),
            1000.5,
        );
        assert!(ctrl.capture().unwrap().offline);
        assert_eq!(ctrl.jobs().entries().len(), 1);
        assert_eq!(read_json(&capture.meta_path)["offline"], true);

        apply_event(
            &mut ctrl,
            "sess-1",
            4,
            "started",
            "series-a",
            1001.0,
            json!({"match_index": 2, "started": true}),
            1001.0,
        );
        assert_eq!(ctrl.capture().unwrap().matches_started, 2);
        assert_eq!(ctrl.jobs().entries()[0].entry.matches, 2);
        let meta_after_started = read_json(&capture.meta_path);
        assert_eq!(meta_after_started["matches_started"], 2);

        // Older duplicate event IDs are ignored once acknowledged.
        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "prepare",
            "stale-series",
            999.5,
            json!({}),
            1001.2,
        );
        assert_eq!(ctrl.ack_event(), 4);
        assert_eq!(ctrl.capture().unwrap().job, "series-a");

        let host = ctrl.build_host_json(1001.5, 0.4);
        assert_eq!(host.state, "capturing");
        assert_eq!(host.status_text, tr("en", "status.recording_offline"));
        assert_eq!(
            host.detail,
            trf(
                "en",
                "status.match_replays",
                &[TextArg::Int(2), TextArg::Int(0)]
            )
        );
        assert_eq!(host.active_job.as_deref(), Some("series-a"));
        assert!((host.capture_elapsed - 1.5).abs() < 0.001);
        assert_eq!(host.active_matches, 2);
        assert_eq!(host.active_reps, 0);
        assert!(host.active_offline);

        // Starting a new series stops and queues the previous one.
        apply_event(
            &mut ctrl,
            "sess-1",
            5,
            "prepare",
            "series-b",
            1002.0,
            json!({"offline": false}),
            1002.0,
        );
        assert_eq!(ctrl.capture().unwrap().job, "series-b");
        let old = ctrl
            .jobs()
            .entries()
            .iter()
            .find(|managed| managed.entry.job == "series-a")
            .unwrap();
        assert_eq!(old.entry.status, "finalizing");
        assert!(ctrl.has_pending_finalize());
        let old_meta = read_json(&capture.meta_path);
        assert!(old_meta["stop_epoch"].is_number());
        assert!(old_meta["ended_epoch"].is_number());

        apply_command(&mut ctrl, "sess-1", 1, "test", 1002.5);
        let result = ctrl.build_host_json(1002.5, 0.5).cmd_result.unwrap();
        assert_eq!(result.seq, 1);
        assert!(!result.ok);
        assert_eq!(result.message, tr("en", "cmd.recording_busy"));
    }

    #[test]
    fn start_capture_failure_marks_entry_failed_and_deletes_raw() {
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        backend.set_start_error("no gpu");
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        fs::create_dir_all(&temp.env.work_dir).unwrap();
        let raw = temp.env.work_dir.join("fail-job_000000_raw.mkv");
        fs::write(&raw, b"old").unwrap();

        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "fail-job",
            1000.0,
            json!({"offline": false}),
            1000.0,
        );
        assert!(ctrl.capture().is_none());
        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.status, "failed");
        assert_eq!(entry.error, "no gpu");
        assert!(entry.finished_epoch > 0.0);
        assert_eq!(
            ctrl.last_error(),
            trf("en", "start.failed_capture_msg", &[TextArg::Str("no gpu")])
        );
        assert!(!raw.exists());
        let history = read_json(&temp.env.history_path());
        assert_eq!(history.as_array().unwrap().len(), 1);
        assert_eq!(history[0]["job"], "fail-job");
        assert_eq!(history[0]["status"], "failed");
        assert!(history[0].get("_uid").is_none());
    }

    #[test]
    fn finish_finalizes_match_with_video_replay_history_and_host_encoding_state() {
        let temp = TempEnv::new();
        fs::create_dir_all(&temp.env.replay_dir).unwrap();
        fs::write(temp.env.replay_dir.join("match-one.rep"), b"replay-bytes").unwrap();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);

        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "series-a",
            1000.0,
            json!({"offline": false}),
            1000.5,
        );
        let raw_path = ctrl.capture().unwrap().raw_path.clone();
        let meta_path = ctrl.capture().unwrap().meta_path.clone();

        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "started",
            "series-a",
            1001.0,
            json!({"match_index": 1}),
            1001.0,
        );
        apply_event(
            &mut ctrl,
            "sess-1",
            3,
            "ended",
            "series-a",
            1010.0,
            json!({
                "offline": false,
                "match_index": 1,
                "ending": "normal",
                "winner": 0,
                "chara_name": ["A", "B"],
                "rep_name": "match-one.rep",
                "rep_bytes": 123
            }),
            1010.5,
        );
        let capture = ctrl.capture().unwrap().clone();
        assert_eq!(capture.replays.len(), 1);
        assert_eq!(capture.replays[0].rep_name, "match-one.rep");
        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.ending, "normal");
        assert_eq!(entry.winner, 0);
        assert_eq!(entry.chara_name, vec![json!("A"), json!("B")]);
        assert_eq!(entry.rep_count, 1);
        assert_eq!(entry.matches, 1);
        let meta = read_json(&meta_path);
        assert_eq!(meta["replays"].as_array().unwrap().len(), 1);
        assert_eq!(meta["replays"][0]["rep_name"], "match-one.rep");
        assert_eq!(meta["report"]["ending"], "normal");

        // Duplicate ended event with same rep name does not attach twice.
        apply_event(
            &mut ctrl,
            "sess-1",
            4,
            "ended",
            "series-a",
            1011.0,
            json!({
                "offline": false,
                "match_index": 1,
                "rep_name": "match-one.rep"
            }),
            1011.0,
        );
        assert_eq!(ctrl.capture().unwrap().replays.len(), 1);

        apply_event(
            &mut ctrl,
            "sess-1",
            5,
            "finish",
            "series-a",
            1020.0,
            json!({}),
            1020.0,
        );
        assert!(ctrl.capture().is_none());
        assert_eq!(ctrl.jobs().entries()[0].entry.status, "finalizing");
        let encoding_host = ctrl.build_host_json(1020.0, 1.0);
        assert_eq!(encoding_host.state, "encoding");
        assert_eq!(encoding_host.status_text, tr("en", "status.exporting"));
        assert!(encoding_host.active_job.is_none());

        let task = run_task(&mut ctrl, false).expect("finalize queued");
        assert_eq!(task.cap.job, "series-a");
        assert_eq!(task.reason, "series ended");

        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.status, "ok");
        assert_eq!(entry.title, "match-one");
        assert_eq!(entry.rep_name, "match-one.rep");
        assert_eq!(entry.rep_count, 1);
        assert_eq!(entry.duration, 5.5);
        assert_eq!(entry.size, 2048);
        assert_eq!(entry.out_width, 1280);
        assert_eq!(entry.out_height, 720);
        assert_eq!(entry.format, "mp4");
        assert_eq!(entry.encode, "copy");
        assert_eq!(entry.crf, 20);
        assert_eq!(entry.error, "");
        assert_eq!(entry.note, "");
        assert!(entry.finished_epoch > 0.0);
        let video = PathBuf::from(&entry.video);
        let rep = PathBuf::from(&entry.rep);
        assert!(video.exists());
        assert_eq!(video.file_name().unwrap(), "match-one.mp4");
        assert!(rep.exists());
        assert_eq!(rep.file_name().unwrap(), "match-one.rep");
        assert_eq!(fs::read(&rep).unwrap(), b"replay-bytes");
        assert_eq!(entry.reps.len(), 1);
        let rep_item = &entry.reps[0];
        assert_eq!(rep_item["name"], "match-one.rep");
        assert_eq!(rep_item["rep_name"], "match-one.rep");
        assert_eq!(rep_item["match_index"], 1);
        assert_eq!(rep_item["ending"], "normal");
        assert_eq!(rep_item["winner"], 0);
        assert_eq!(rep_item["chara_name"], json!(["A", "B"]));
        assert_eq!(rep_item["rep_bytes"], 123);
        assert_eq!(rep_item["offline"], false);
        assert!(!raw_path.exists());
        assert!(!meta_path.exists());

        let history = read_json(&temp.env.history_path());
        assert_eq!(history.as_array().unwrap().len(), 1);
        assert_eq!(history[0]["job"], "series-a");
        assert_eq!(history[0]["status"], "ok");
        assert_eq!(history[0]["rep_name"], "match-one.rep");
        assert_eq!(history[0]["folder"], entry.folder);
        assert!(history[0].get("_uid").is_none());

        // Late replay-only event for the same completed replay is ignored.
        apply_event(
            &mut ctrl,
            "sess-1",
            6,
            "ended",
            "series-a",
            1030.0,
            json!({
                "offline": true,
                "rep_name": "match-one.rep",
                "match_index": 1
            }),
            1030.0,
        );
        assert_eq!(ctrl.jobs().entries().len(), 1);
        assert_eq!(ctrl.jobs().entries()[0].entry.reps.len(), 1);
    }

    #[test]
    fn abort_discards_job_and_files_without_history() {
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "cancel-me",
            1000.0,
            json!({"offline": false}),
            1000.0,
        );
        let raw = ctrl.capture().unwrap().raw_path.clone();
        let meta = ctrl.capture().unwrap().meta_path.clone();
        assert!(raw.exists());
        assert!(meta.exists());
        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "abort",
            "cancel-me",
            1000.5,
            json!({}),
            1000.5,
        );
        assert!(ctrl.capture().is_none());
        assert!(ctrl.jobs().entries().is_empty());
        assert!(!raw.exists());
        assert!(!meta.exists());
        assert!(!ctrl.has_pending_finalize());
        assert!(!temp.env.history_path().exists());
    }

    #[test]
    fn finalization_failures_mark_failed_and_keep_diagnostic_raw() {
        // Invalid raw probe.
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "bad-raw",
            1000.0,
            json!({"offline": false}),
            1000.0,
        );
        let raw = ctrl.capture().unwrap().raw_path.clone();
        let meta = ctrl.capture().unwrap().meta_path.clone();
        backend.set_probe(&raw, MediaInfo::default());
        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "finish",
            "bad-raw",
            1001.0,
            json!({}),
            1001.0,
        );
        run_task(&mut ctrl, false).expect("queued invalid raw task");
        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.status, "failed");
        assert_eq!(entry.error, tr("en", "err.invalid_capture"));
        assert_eq!(
            ctrl.last_error(),
            trf(
                "en",
                "err.export_failed_job",
                &[TextArg::Str("bad-raw"), TextArg::Str(&entry.error)]
            )
        );
        let raw_name = raw.file_name().unwrap().to_string_lossy().into_owned();
        let failed_raw = temp.env.work_dir.join(replace_raw_suffix(&raw_name));
        assert!(!raw.exists());
        assert!(failed_raw.exists());
        assert!(meta.exists());
        assert_eq!(read_json(&temp.env.history_path())[0]["status"], "failed");

        // Remux error path.
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        backend.set_remux_error("boom");
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "fail-remux",
            1000.0,
            json!({"offline": true}),
            1000.0,
        );
        let raw = ctrl.capture().unwrap().raw_path.clone();
        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "finish",
            "fail-remux",
            1001.0,
            json!({}),
            1001.0,
        );
        run_task(&mut ctrl, false).expect("queued remux task");
        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.status, "failed");
        assert_eq!(
            entry.error,
            trf("en", "err.export_video", &[TextArg::Str("boom")])
        );
        assert!(entry.video.is_empty());
        let raw_name = raw.file_name().unwrap().to_string_lossy().into_owned();
        let failed_raw = temp.env.work_dir.join(replace_raw_suffix(&raw_name));
        assert!(!raw.exists());
        assert!(failed_raw.exists());
    }

    #[test]
    fn finalization_cancel_defers_and_preserves_raw_and_finalizing_status() {
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "cancel-finalize",
            1000.0,
            json!({"offline": false}),
            1000.0,
        );
        let raw = ctrl.capture().unwrap().raw_path.clone();
        let meta = ctrl.capture().unwrap().meta_path.clone();
        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "finish",
            "cancel-finalize",
            1001.0,
            json!({}),
            1001.0,
        );
        run_task(&mut ctrl, true).expect("queued cancel task");
        assert_eq!(ctrl.jobs().entries()[0].entry.status, "finalizing");
        assert!(raw.exists());
        assert!(meta.exists());
        assert!(!temp.env.history_path().exists());
        let out_dir = temp.env.resolve_output_dir("");
        if out_dir.exists() {
            fn has_part(dir: &Path) -> bool {
                fs::read_dir(dir).unwrap().flatten().any(|entry| {
                    let path = entry.path();
                    if path.is_dir() {
                        has_part(&path)
                    } else {
                        entry.file_name().to_string_lossy().contains(".part.")
                    }
                })
            }
            assert!(!has_part(&out_dir));
        }
    }

    #[test]
    fn partial_finalization_without_match_end_adds_note() {
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "partial-job",
            1000.0,
            json!({"offline": false}),
            1000.0,
        );
        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "finish",
            "partial-job",
            1001.0,
            json!({}),
            1001.0,
        );
        run_task(&mut ctrl, false).expect("queued partial task");
        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.status, "partial");
        assert!(PathBuf::from(&entry.video).exists());
        assert_eq!(entry.error, "");
        assert_eq!(entry.note, tr("en", "note.no_match_ended"));
    }

    #[test]
    fn panic_during_finalization_marks_internal_error_and_keeps_raw() {
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "panic-job",
            1000.0,
            json!({"offline": false}),
            1000.0,
        );
        let raw = ctrl.capture().unwrap().raw_path.clone();
        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "finish",
            "panic-job",
            1001.0,
            json!({}),
            1001.0,
        );
        let task = ctrl.pop_finalize_task().expect("queued panic task");
        let work = ctrl.begin_finalize(task);
        ctrl.commit_finalize(work, FinalizeExecution::Panicked);
        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.status, "failed");
        assert_eq!(entry.error, "internal error during finalization");
        assert!(entry.finished_epoch > 0.0);
        assert_eq!(ctrl.last_error(), "internal error during finalization");
        assert!(raw.exists());
        let history = read_json(&temp.env.history_path());
        assert_eq!(history[0]["status"], "failed");
        assert_eq!(history[0]["error"], "internal error during finalization");
    }

    #[test]
    fn pending_replay_from_late_ended_event_is_consumed_during_finalization() {
        let temp = TempEnv::new();
        fs::create_dir_all(&temp.env.replay_dir).unwrap();
        fs::write(temp.env.replay_dir.join("late.rep"), b"late-bytes").unwrap();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "series-late",
            1000.0,
            json!({"offline": false}),
            1000.0,
        );
        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "finish",
            "series-late",
            1001.0,
            json!({}),
            1001.0,
        );
        assert_eq!(ctrl.jobs().entries()[0].entry.status, "finalizing");

        // A new capture starts while the previous series awaits finalization.
        apply_event(
            &mut ctrl,
            "sess-1",
            3,
            "prepare",
            "series-next",
            1002.0,
            json!({"offline": false}),
            1002.0,
        );
        assert_eq!(ctrl.capture().unwrap().job, "series-next");

        // Late ended event for the finalizing job defers into pendingReplays.
        apply_event(
            &mut ctrl,
            "sess-1",
            4,
            "ended",
            "series-late",
            1003.0,
            json!({
                "offline": false,
                "match_index": 1,
                "ending": "timeout",
                "winner": 1,
                "chara_name": ["C", "D"],
                "rep_name": "late.rep",
                "rep_bytes": 42
            }),
            1003.0,
        );
        let late = ctrl
            .jobs()
            .entries()
            .iter()
            .find(|managed| managed.entry.job == "series-late")
            .unwrap();
        assert_eq!(late.entry.status, "finalizing");
        assert_eq!(late.entry.reps.len(), 0);

        run_task(&mut ctrl, false).expect("series-late task queued");
        let late = ctrl
            .jobs()
            .entries()
            .iter()
            .find(|managed| managed.entry.job == "series-late")
            .unwrap();
        assert_eq!(late.entry.status, "ok");
        assert_eq!(late.entry.rep_name, "late.rep");
        assert_eq!(late.entry.ending, "timeout");
        assert_eq!(late.entry.winner, 1);
        assert_eq!(late.entry.chara_name, vec![json!("C"), json!("D")]);
        assert_eq!(late.entry.reps.len(), 1);
        assert_eq!(late.entry.reps[0]["match_index"], 1);
        assert_eq!(late.entry.reps[0]["rep_bytes"], 42);
        assert!(PathBuf::from(&late.entry.rep).exists());
        assert_eq!(ctrl.capture().unwrap().job, "series-next");
    }

    #[test]
    fn replay_only_events_create_replay_folder_ignore_duplicates_and_report_failures() {
        let temp = TempEnv::new();
        fs::create_dir_all(&temp.env.replay_dir).unwrap();
        fs::write(temp.env.replay_dir.join("offline-round.rep"), b"round").unwrap();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);

        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "ended",
            "offline-series",
            1000.0,
            json!({
                "offline": true,
                "rep_name": "offline-round.rep",
                "match_index": 1,
                "ending": "timeout",
                "winner": 1,
                "chara_name": ["X", "Y"],
                "rep_bytes": 77
            }),
            1000.0,
        );
        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.status, "replay_only");
        assert_eq!(entry.title, "offline-round");
        assert_eq!(entry.rep_name, "offline-round.rep");
        assert_eq!(entry.rep_count, 1);
        assert_eq!(entry.matches, 0);
        assert_eq!(entry.note, tr("en", "note.replay_only_saved"));
        let copied = PathBuf::from(&entry.rep);
        assert!(copied.exists());
        assert_eq!(fs::read(&copied).unwrap(), b"round");
        assert_eq!(entry.reps[0]["match_index"], 1);
        assert_eq!(entry.reps[0]["ending"], "timeout");
        assert_eq!(entry.reps[0]["winner"], 1);
        assert_eq!(entry.reps[0]["chara_name"], json!(["X", "Y"]));
        assert_eq!(entry.reps[0]["offline"], true);
        assert_eq!(
            read_json(&temp.env.history_path())[0]["status"],
            "replay_only"
        );

        // Duplicate replay-only event with the same rep name is ignored.
        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "ended",
            "offline-series",
            1001.0,
            json!({"offline": true, "rep_name": "offline-round.rep", "match_index": 1}),
            1001.0,
        );
        assert_eq!(ctrl.jobs().entries().len(), 1);
        assert_eq!(ctrl.jobs().entries()[0].entry.reps.len(), 1);

        // Offline replay-only without a rep name returns early.
        apply_event(
            &mut ctrl,
            "sess-1",
            3,
            "ended",
            "empty-offline",
            1002.0,
            json!({"offline": true, "rep_name": ""}),
            1002.0,
        );
        assert_eq!(ctrl.jobs().entries().len(), 1);

        // Missing replay fails and sets lastError.
        apply_event(
            &mut ctrl,
            "sess-1",
            4,
            "ended",
            "missing-job",
            1003.0,
            json!({"offline": false, "rep_name": "missing.rep"}),
            1003.0,
        );
        let missing = ctrl
            .jobs()
            .entries()
            .iter()
            .find(|managed| managed.entry.job == "missing-job")
            .unwrap();
        assert_eq!(missing.entry.status, "failed");
        let missing_error = tr("en", "err.replay_not_found");
        assert_eq!(missing.entry.error, missing_error);
        assert_eq!(
            ctrl.last_error(),
            format!("Replay missing-job: {missing_error}")
        );

        // No saved replay with save_error stores the raw error for a new job.
        apply_event(
            &mut ctrl,
            "sess-1",
            5,
            "ended",
            "no-save-job",
            1004.0,
            json!({"offline": false, "rep_name": "", "save_error": "disk full"}),
            1004.0,
        );
        let no_save = ctrl
            .jobs()
            .entries()
            .iter()
            .find(|managed| managed.entry.job == "no-save-job")
            .unwrap();
        assert_eq!(no_save.entry.status, "failed");
        assert_eq!(no_save.entry.error, "disk full");
        assert_eq!(ctrl.last_error(), "Replay no-save-job: disk full");
    }

    #[test]
    fn existing_video_entry_attaches_late_replay_and_records_missing_replay_notes() {
        let temp = TempEnv::new();
        let output_dir = temp.env.videos_dir.join("UNI2-Recordings");
        let folder = output_dir.join("old-series");
        fs::create_dir_all(&folder).unwrap();
        let video = folder.join("old-series.mp4");
        fs::write(&video, b"existing-video").unwrap();
        fs::create_dir_all(&temp.env.work_dir).unwrap();
        let history = json!([{
            "job": "old-series",
            "kind": "match",
            "status": "partial",
            "title": "old-series",
            "video": video.to_string_lossy(),
            "rep": "",
            "folder": folder.to_string_lossy(),
            "created_epoch": 900.0,
            "finished_epoch": 950.0,
            "format": "mp4",
            "encode": "copy",
            "crf": 20,
            "winner": -1,
            "chara_name": [],
            "reps": [],
            "rep_name": "",
            "rep_count": 0,
            "offline": true,
            "matches": 1
        }]);
        fs::write(
            temp.env.history_path(),
            serde_json::to_vec(&history).unwrap(),
        )
        .unwrap();
        fs::create_dir_all(&temp.env.replay_dir).unwrap();
        fs::write(temp.env.replay_dir.join("late-attach.rep"), b"late").unwrap();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);

        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "ended",
            "old-series",
            1000.0,
            json!({
                "offline": true,
                "rep_name": "late-attach.rep",
                "match_index": 2,
                "ending": "normal",
                "winner": 0,
                "chara_name": ["A", "B"],
                "rep_bytes": 4
            }),
            1000.0,
        );
        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.status, "ok");
        assert_eq!(entry.video, video.to_string_lossy());
        assert_eq!(entry.note, tr("en", "note.replay_attached_later"));
        assert_eq!(entry.error, "");
        assert_eq!(entry.reps.len(), 1);
        let attached = folder.join("late-attach.rep");
        assert!(attached.exists());
        assert_eq!(entry.rep, attached.to_string_lossy());
        assert_eq!(
            entry.reps[0]["path"],
            json!(attached.to_string_lossy().into_owned())
        );
        assert_eq!(read_json(&temp.env.history_path())[0]["status"], "ok");

        apply_event(
            &mut ctrl,
            "sess-1",
            2,
            "ended",
            "old-series",
            1001.0,
            json!({"offline": false, "rep_name": "missing-late.rep"}),
            1001.0,
        );
        let entry = &ctrl.jobs().entries()[0].entry;
        // Existing ok entries keep their status while recording the problem note.
        assert_eq!(entry.status, "ok");
        assert!(entry.note.contains(tr("en", "err.replay_not_found")));
        assert_eq!(entry.video, video.to_string_lossy());

        apply_event(
            &mut ctrl,
            "sess-1",
            3,
            "ended",
            "old-series",
            1002.0,
            json!({"offline": false, "rep_name": "", "save_error": "nope"}),
            1002.0,
        );
        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.status, "ok");
        assert!(entry.note.contains(&trf(
            "en",
            "err.replay_not_saved_detail",
            &[TextArg::Str("nope")]
        )));
    }

    #[test]
    fn settings_language_disabled_behavior_and_host_contract_are_preserved() {
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);

        let host_path = temp.env.host_path();
        let initial = read_json(&host_path);
        assert_eq!(initial["proto"], 1);
        assert_eq!(initial["host_version"], NATIVE_VERSION);
        assert_eq!(initial["state"], "idle");
        assert_eq!(initial["status_text"], tr("en", "status.waiting"));
        assert_eq!(initial["detail"], "");
        assert!(initial["active_job"].is_null());
        assert!(initial["cmd_result"].is_null());
        assert_eq!(initial["host_config"]["geometry"], "backbuffer");
        assert_eq!(initial["host_config"]["offset"], "0,0");
        assert_eq!(
            initial["host_config"]["audio"],
            tr("en", "hostconfig.audio_wasapi")
        );
        assert_eq!(initial["host_config"]["audio_only_game"], true);
        assert_eq!(
            initial["host_config"]["audio_fallback"],
            tr("en", "hostconfig.audio_fallback")
        );
        assert_eq!(
            initial["host_config"]["encoder"],
            tr("en", "hostconfig.encoder")
        );
        assert_eq!(initial["jobs"], json!([]));

        assert_eq!(
            ctrl.apply_state_value(&json!([]), 1000.0),
            StateApply::Invalid
        );
        assert_eq!(
            ctrl.apply_state_value(&json!({"proto": 2, "session": "bad"}), 1000.0),
            StateApply::UnsupportedProtocol
        );

        let custom_output = temp.root.join("custom-out");
        let state = json!({
            "proto": 1,
            "session": "sess-settings",
            "settings": {
                "enabled": true,
                "format": "mkv",
                "encode": "encode",
                "crf": 99,
                "tail_sec": 40,
                "output_dir": custom_output.to_string_lossy(),
                "hud": false,
                "quality": "alto",
                "fps": 30,
                "language": "pt-BR"
            }
        });
        assert_eq!(ctrl.apply_state_value(&state, 1000.5), StateApply::Accepted);
        let settings = ctrl.settings().clone();
        assert!(settings.enabled);
        assert_eq!(settings.format, "mkv");
        assert_eq!(settings.encode, "encode");
        assert_eq!(settings.crf, 32);
        assert_eq!(settings.tail_sec, 30);
        assert_eq!(settings.output_dir, custom_output.to_string_lossy());
        assert!(!settings.hud);
        assert_eq!(settings.quality, "alto");
        assert_eq!(settings.fps, 30);
        assert_eq!(settings.language, "pt-BR");
        assert_eq!(ctrl.output_dir(), custom_output.as_path());
        assert_eq!(ctrl.language(), "pt-BR");
        let host = ctrl.build_host_json(1000.5, 0.1);
        assert_eq!(host.status_text, tr("pt-BR", "status.waiting"));
        assert_eq!(
            host.host_config.audio,
            tr("pt-BR", "hostconfig.audio_wasapi")
        );
        assert_eq!(host.output_dir, custom_output.to_string_lossy());

        // Disabled settings cause prepare events to be ignored.
        assert_eq!(
            ctrl.apply_state_value(
                &json!({
                    "proto": 1,
                    "session": "sess-settings",
                    "settings": {"enabled": false}
                }),
                1001.0
            ),
            StateApply::Accepted
        );
        assert!(!ctrl.settings().enabled);
        apply_event(
            &mut ctrl,
            "sess-settings",
            1,
            "prepare",
            "ignored-series",
            1001.0,
            json!({"offline": false}),
            1001.0,
        );
        assert!(ctrl.capture().is_none());
        assert!(ctrl.jobs().entries().is_empty());
        assert_eq!(ctrl.ack_event(), 1);

        // Commands update host cmd_result and localize in the selected language.
        apply_command(&mut ctrl, "sess-settings", 1, "bogus", 1002.0);
        let host = ctrl.build_host_json(1002.0, 0.2);
        let result = host.cmd_result.as_ref().unwrap();
        assert_eq!(result.seq, 1);
        assert!(!result.ok);
        assert_eq!(
            result.message,
            trf("pt-BR", "cmd.unknown", &[TextArg::Str("bogus")])
        );
        assert_eq!(host.cmd_seq, 1);
        ctrl.write_host_json_at(1002.0, 0.2);
        let written = read_json(&temp.env.host_path());
        assert_eq!(written["cmd_result"]["seq"], 1);
        assert_eq!(written["cmd_result"]["ok"], false);
    }

    #[test]
    fn test_command_timer_runs_and_is_excluded_from_history() {
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_command(&mut ctrl, "sess-1", 1, "test", 1000.0);
        let result = ctrl.build_host_json(1000.0, 0.0).cmd_result.unwrap();
        assert!(result.ok);
        assert_eq!(
            result.message,
            trf("en", "cmd.test_started", &[TextArg::Int(5)])
        );
        let capture = ctrl.capture().expect("test capture active").clone();
        assert_eq!(capture.kind, "test");
        assert!(capture.job.starts_with("test-"));
        assert!(capture.has_stop_at);
        assert_eq!(capture.stop_at, 1005.0);
        assert_eq!(ctrl.jobs().entries()[0].entry.kind, "test");

        let host = ctrl.build_host_json(1002.0, 0.5);
        assert_eq!(host.state, "test");
        assert_eq!(host.status_text, tr("en", "status.test"));
        assert_eq!(
            host.detail,
            trf("en", "status.remaining", &[TextArg::Float1(3.0)])
        );
        assert_eq!(host.active_job.as_deref(), Some(capture.job.as_str()));
        assert!((host.capture_elapsed - 2.0).abs() < 0.001);

        ctrl.tick_once_at(1005.0, 0.6);
        assert!(ctrl.capture().is_none());
        let encoding = ctrl.build_host_json(1005.0, 0.6);
        assert_eq!(encoding.state, "encoding");
        assert_eq!(encoding.status_text, tr("en", "status.exporting"));
        assert_eq!(ctrl.jobs().entries()[0].entry.status, "finalizing");

        run_task(&mut ctrl, false).expect("test finalize task queued");
        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.kind, "test");
        assert_eq!(entry.status, "ok");
        assert!(entry.title.starts_with("capture_test_"));
        assert_eq!(entry.folder, ctrl.env().display_path(ctrl.output_dir()));
        assert!(PathBuf::from(&entry.video).exists());
        assert!(!capture.raw_path.exists());
        assert!(!temp.env.history_path().exists());
    }

    #[test]
    fn capture_timers_handle_max_duration_heartbeat_and_fatal_failure() {
        // Maximum capture duration.
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "long-series",
            1000.0,
            json!({"offline": false}),
            1000.0,
        );
        ctrl.tick_once_at(2801.0, 0.1);
        assert!(ctrl.capture().is_none());
        let task = ctrl.pop_finalize_task().expect("max capture task queued");
        assert_eq!(task.cap.note, tr("en", "note.max_capture_time"));
        assert_eq!(task.reason, "maximum capture time");

        // Heartbeat loss via state.json polling.
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_event(
            &mut ctrl,
            "hb-session",
            1,
            "prepare",
            "hb-series",
            1000.0,
            json!({"offline": false}),
            1000.0,
        );
        fs::write(
            temp.env.state_path(),
            serde_json::to_vec(&json!({
                "proto": 1,
                "session": "hb-session",
                "seq": 1,
                "rev": 1,
                "events": {},
                "cmd": {}
            }))
            .unwrap(),
        )
        .unwrap();
        ctrl.tick_once_at(2000.0, 0.1);
        assert_eq!(ctrl.last_state_epoch(), 2000.0);
        assert!(ctrl.capture().is_some());
        ctrl.tick_once_at(2021.0, 0.2);
        assert!(ctrl.capture().is_none());
        let task = ctrl.pop_finalize_task().expect("heartbeat task queued");
        assert_eq!(task.cap.note, tr("en", "note.heartbeat_lost"));
        assert_eq!(task.reason, "heartbeat perdido");

        // Fatal capture failure adds localized note and ends the capture.
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        backend.set_fatal(Some("gpu lost"));
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "fatal-series",
            1000.0,
            json!({"offline": false}),
            1000.0,
        );
        ctrl.tick_once_at(1001.0, 0.1);
        assert!(ctrl.capture().is_none());
        let task = ctrl.pop_finalize_task().expect("fatal task queued");
        assert_eq!(
            task.cap.note,
            trf(
                "en",
                "note.recording_interrupted_detail",
                &[TextArg::Str("gpu lost")]
            )
        );
        assert!(task.cap.has_ended);
        assert_eq!(task.cap.ended_epoch, 1001.0);
        assert_eq!(task.reason, "recording failed");
    }

    #[test]
    fn stop_audio_notes_and_session_restart_finalization_are_recorded() {
        let temp = TempEnv::new();
        let backend = FakeBackend::new();
        backend.set_stop_result(CaptureResult {
            audio_ok: false,
            audio_only_game: false,
            audio_error: "device lost".into(),
            ..CaptureResult::default()
        });
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        apply_event(
            &mut ctrl,
            "sess-1",
            1,
            "prepare",
            "audio-series",
            1000.0,
            json!({"offline": false}),
            1000.0,
        );
        apply_command(&mut ctrl, "sess-1", 1, "bogus", 1000.5);
        assert!(ctrl.build_host_json(1000.5, 0.1).cmd_result.is_some());

        // A new Lua session finalizes the active capture and resets ack/command state.
        let new_session = json!({
            "proto": 1,
            "session": "sess-2",
            "events": {
                "1": {
                    "id": 1,
                    "type": "prepare",
                    "job": "fresh-series",
                    "time": 1001.0,
                    "payload": {"offline": false}
                }
            }
        });
        assert_eq!(
            ctrl.apply_state_value(&new_session, 1001.0),
            StateApply::Accepted
        );
        assert_eq!(ctrl.session(), "sess-2");
        assert_eq!(ctrl.ack_event(), 1);
        assert_eq!(ctrl.cmd_seq(), 0);
        assert_eq!(ctrl.capture().unwrap().job, "fresh-series");
        let stopped = ctrl
            .jobs()
            .entries()
            .iter()
            .find(|managed| managed.entry.job == "audio-series")
            .unwrap();
        assert_eq!(stopped.entry.status, "finalizing");
        assert_eq!(stopped.entry.note, tr("en", "note.lua_restarted"));
        let task = ctrl.pop_finalize_task().expect("restart task queued");
        assert_eq!(task.reason, "Lua session restarted");
        assert_eq!(task.cap.note, tr("en", "note.lua_restarted"));
        assert_eq!(
            task.cap.audio_note,
            trf("en", "note.no_audio", &[TextArg::Str("device lost")])
        );
    }

    #[test]
    fn recovery_restores_interrupted_jobs_rewrites_missing_meta_and_cleans_small_raws() {
        let temp = TempEnv::new();
        fs::create_dir_all(&temp.env.work_dir).unwrap();
        fs::create_dir_all(&temp.env.replay_dir).unwrap();
        fs::write(temp.env.replay_dir.join("old.rep"), b"old-replay").unwrap();

        let raw_a = temp.env.work_dir.join("20260101-120000_000001_raw.mkv");
        fs::write(&raw_a, vec![1u8; 30_000]).unwrap();
        let meta_a = PathBuf::from(format!("{}.json", raw_a.to_string_lossy()));
        fs::write(
            &meta_a,
            serde_json::to_vec(&json!({
                "version": NATIVE_VERSION,
                "job": "series-recover",
                "kind": "match",
                "uid": "ignored-legacy-uid",
                "settings": {
                    "format": "mkv",
                    "encode": "copy",
                    "crf": 22,
                    "tail_sec": 0,
                    "output_dir": "",
                    "hud": true,
                    "quality": "equilibrado",
                    "fps": 60,
                    "language": "en"
                },
                "started_epoch": 900.0,
                "ended_epoch": 950.0,
                "offline": false,
                "matches_started": 1,
                "matches_ended": 1,
                "rep_name": "old.rep",
                "report": {
                    "ending": "normal",
                    "winner": 0,
                    "chara_name": ["A", "B"]
                },
                "replays": [{
                    "rep_name": "old.rep",
                    "match_index": 1,
                    "offline": false,
                    "saved_epoch": 950.0,
                    "report": {
                        "ending": "normal",
                        "winner": 0,
                        "chara_name": ["A", "B"]
                    }
                }]
            }))
            .unwrap(),
        )
        .unwrap();

        let raw_b = temp.env.work_dir.join("20260101-120001_000002_raw.mkv");
        fs::write(&raw_b, vec![2u8; 30_000]).unwrap();
        let meta_b = PathBuf::from(format!("{}.json", raw_b.to_string_lossy()));
        assert!(!meta_b.exists());

        let raw_small = temp.env.work_dir.join("20260101-120002_000003_raw.mkv");
        fs::write(&raw_small, vec![3u8; 100]).unwrap();
        let meta_small = PathBuf::from(format!("{}.json", raw_small.to_string_lossy()));
        fs::write(&meta_small, b"{}").unwrap();

        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);
        assert!(!raw_small.exists());
        assert!(!meta_small.exists());
        assert_eq!(ctrl.jobs().entries().len(), 2);
        let recovered_a = ctrl
            .jobs()
            .entries()
            .iter()
            .find(|managed| managed.entry.job == "series-recover")
            .unwrap();
        assert_eq!(recovered_a.entry.status, "finalizing");
        assert_eq!(recovered_a.entry.note, "");
        let recovered_b = ctrl
            .jobs()
            .entries()
            .iter()
            .find(|managed| managed.entry.job == "20260101-120001_000002")
            .unwrap();
        assert_eq!(recovered_b.entry.status, "finalizing");
        assert_eq!(
            recovered_b.entry.note,
            tr("en", "note.recording_interrupted")
        );
        let rewritten_b = read_json(&meta_b);
        assert_eq!(rewritten_b["job"], "20260101-120001_000002");
        assert_eq!(rewritten_b["kind"], "match");
        assert!(rewritten_b["settings"].is_object());
        assert!(rewritten_b["report"].is_object());

        let task_a = ctrl.pop_finalize_task().expect("recovered A queued");
        assert_eq!(task_a.cap.job, "series-recover");
        assert_eq!(task_a.reason, "recovered");
        assert!(task_a.cap.has_ended);
        assert_eq!(task_a.cap.ended_epoch, 950.0);
        assert_eq!(task_a.cap.started_epoch, 900.0);
        assert_eq!(task_a.cap.replays.len(), 1);
        ctrl.run_finalize_task(task_a, &AtomicBool::new(false));
        let recovered_a = ctrl
            .jobs()
            .entries()
            .iter()
            .find(|managed| managed.entry.job == "series-recover")
            .unwrap();
        assert_eq!(recovered_a.entry.status, "ok");
        assert_eq!(recovered_a.entry.format, "mkv");
        assert_eq!(recovered_a.entry.profile, "equilibrado");
        assert_eq!(recovered_a.entry.note, tr("en", "note.recovered"));
        assert_eq!(recovered_a.entry.ending, "normal");
        assert_eq!(recovered_a.entry.rep_name, "old.rep");
        assert!(PathBuf::from(&recovered_a.entry.rep).exists());
        assert!(!raw_a.exists());
        assert!(!meta_a.exists());

        let task_b = ctrl.pop_finalize_task().expect("recovered B queued");
        assert_eq!(task_b.cap.job, "20260101-120001_000002");
        assert!(task_b
            .cap
            .note
            .contains(tr("en", "note.recording_interrupted")));
        let started_b = task_b.cap.started_epoch;
        assert!(started_b > 0.0);
        ctrl.run_finalize_task(task_b, &AtomicBool::new(false));
        let recovered_b = ctrl
            .jobs()
            .entries()
            .iter()
            .find(|managed| managed.entry.job == "20260101-120001_000002")
            .unwrap();
        assert_eq!(recovered_b.entry.status, "partial");
        assert!(recovered_b.entry.note.contains(tr("en", "note.recovered")));
        assert!(recovered_b
            .entry
            .note
            .contains(tr("en", "note.recording_interrupted")));
        assert!(recovered_b
            .entry
            .note
            .contains(tr("en", "note.no_match_ended")));
        let history = read_json(&temp.env.history_path());
        assert_eq!(history.as_array().unwrap().len(), 2);
    }

    #[test]
    fn orphan_replay_scan_imports_once_after_grace_period() {
        let temp = TempEnv::new();
        fs::create_dir_all(&temp.env.replay_dir).unwrap();
        let orphan_name = "some_MR-20260101-120000.rep";
        let orphan_path = temp.env.replay_dir.join(orphan_name);
        fs::write(&orphan_path, b"orphan-replay").unwrap();
        let backend = FakeBackend::new();
        let mut ctrl = controller(&temp, &backend, 1000.0, 0.0);

        ctrl.tick_once_at(1000.5, 0.5);
        assert!(ctrl.jobs().entries().is_empty());
        ctrl.tick_once_at(1000.5, 3.1);
        assert_eq!(ctrl.jobs().entries().len(), 1);
        let entry = &ctrl.jobs().entries()[0].entry;
        assert_eq!(entry.job, "20260101-120000");
        assert_eq!(entry.status, "replay_only");
        assert_eq!(entry.rep_name, orphan_name);
        assert_eq!(entry.title, "some_MR-20260101-120000");
        assert_eq!(entry.matches, 1);
        assert_eq!(entry.rep_count, 1);
        assert_eq!(entry.note, tr("en", "note.replay_recovered"));
        let copied = PathBuf::from(&entry.rep);
        assert!(copied.exists());
        assert_eq!(fs::read(&copied).unwrap(), b"orphan-replay");
        assert_eq!(entry.reps[0]["rep_name"], orphan_name);
        assert_eq!(entry.reps[0]["match_index"], 1);
        assert_eq!(entry.reps[0]["offline"], false);
        assert!(orphan_path.exists());
        assert_eq!(
            read_json(&temp.env.history_path())[0]["status"],
            "replay_only"
        );

        ctrl.tick_once_at(1000.5, 4.0);
        assert_eq!(ctrl.jobs().entries().len(), 1);
    }
}
