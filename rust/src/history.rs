//! Persistent recording history and settings normalization.
//!
//! These types mirror the existing native controller's history.json contract.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::jobs::JobRegistry;
use crate::protocol::RecorderSettings;

pub const MAX_HISTORY_ENTRIES: usize = 40;
pub const COMPLETED_STATUSES: &[&str] = &["ok", "partial", "failed", "replay_only"];

impl RecorderSettings {
    /// Apply the same bounds and enum fallbacks as the legacy native controller.
    pub fn normalize(&mut self) {
        self.format = if self.format == "mkv" { "mkv" } else { "mp4" }.into();
        self.encode = if self.encode == "encode" {
            "encode"
        } else {
            "copy"
        }
        .into();
        self.crf = self.crf.clamp(14, 32);
        self.tail_sec = self.tail_sec.min(30);
        self.quality = match self.quality.as_str() {
            "leve" | "equilibrado" | "alto" => self.quality.clone(),
            _ => "leve".into(),
        };
        self.fps = if self.fps == 30 { 30 } else { 60 };
        self.language = normalize_language(&self.language).into();
    }
}

pub fn normalize_language(language: &str) -> &'static str {
    match language.to_ascii_lowercase().as_str() {
        "pt" | "pt-br" | "pt_br" => "pt-BR",
        "es" | "es-es" | "es_es" => "es",
        _ => "en",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryEntry {
    pub job: String,
    pub kind: String,
    pub status: String,
    pub title: String,
    pub video: String,
    pub rep: String,
    pub duration: f64,
    pub size: i64,
    pub format: String,
    pub encode: String,
    pub crf: i32,
    pub created_epoch: f64,
    pub finished_epoch: f64,
    pub ending: String,
    pub winner: i32,
    pub chara_name: Vec<serde_json::Value>,
    pub error: String,
    pub note: String,
    pub rep_name: String,
    pub rep_bytes: i64,
    pub offline: bool,
    pub matches: i32,
    pub rep_count: i32,
    pub reps: Vec<serde_json::Value>,
    pub folder: String,
    pub profile: String,
    pub out_width: i32,
    pub out_height: i32,
    /// Legacy identity used only while loading; the C++ controller never serializes it.
    #[serde(rename = "_uid", skip_serializing, default)]
    pub uid: String,
}

impl Default for HistoryEntry {
    fn default() -> Self {
        Self {
            job: String::new(),
            kind: "match".into(),
            status: String::new(),
            title: String::new(),
            video: String::new(),
            rep: String::new(),
            duration: 0.0,
            size: 0,
            format: "mp4".into(),
            encode: "copy".into(),
            crf: 20,
            created_epoch: 0.0,
            finished_epoch: 0.0,
            ending: String::new(),
            winner: -1,
            chara_name: Vec::new(),
            error: String::new(),
            note: String::new(),
            rep_name: String::new(),
            rep_bytes: 0,
            offline: false,
            matches: 0,
            rep_count: 0,
            reps: Vec::new(),
            folder: String::new(),
            profile: "leve".into(),
            out_width: 0,
            out_height: 0,
            uid: String::new(),
        }
    }
}

impl HistoryEntry {
    /// Read one entry using the same defaults and coercions as EntryFromJson in C++.
    pub fn from_legacy_json(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let job = get_string(object, "job", "");
        if job.is_empty() {
            return None;
        }
        let kind = {
            let kind = get_string(object, "kind", "match");
            if kind.is_empty() {
                "match".to_string()
            } else {
                kind
            }
        };
        let created_epoch = get_f64(object, "created_epoch", 0.0);
        let finished_epoch = get_f64(object, "finished_epoch", created_epoch);
        let chara_name = object
            .get("chara_name")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let reps = object
            .get("reps")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let uid = get_string(object, "_uid", "");
        let uid = if uid.is_empty() {
            format!("{job}:{created_epoch:.3}")
        } else {
            uid
        };
        Some(Self {
            job,
            kind,
            status: get_string(object, "status", ""),
            title: get_string(object, "title", ""),
            video: get_string(object, "video", ""),
            rep: get_string(object, "rep", ""),
            duration: get_f64(object, "duration", 0.0),
            size: get_f64(object, "size", 0.0) as i64,
            format: get_string(object, "format", "mp4"),
            encode: get_string(object, "encode", "copy"),
            crf: get_f64(object, "crf", 20.0) as i32,
            created_epoch,
            finished_epoch,
            ending: get_string(object, "ending", ""),
            winner: get_f64(object, "winner", -1.0) as i32,
            chara_name,
            error: get_string(object, "error", ""),
            note: get_string(object, "note", ""),
            rep_name: get_string(object, "rep_name", ""),
            rep_bytes: get_f64(object, "rep_bytes", 0.0) as i64,
            offline: get_bool(object, "offline", false),
            matches: get_f64(object, "matches", 0.0) as i32,
            rep_count: get_f64(object, "rep_count", 0.0) as i32,
            reps,
            folder: get_string(object, "folder", ""),
            profile: get_string(object, "profile", "leve"),
            out_width: get_f64(object, "out_width", 0.0) as i32,
            out_height: get_f64(object, "out_height", 0.0) as i32,
            uid,
        })
    }

    pub fn is_persistable(&self) -> bool {
        !self.job.is_empty()
            && self.kind != "test"
            && COMPLETED_STATUSES.contains(&self.status.as_str())
    }
}

fn get_string(object: &serde_json::Map<String, Value>, key: &str, fallback: &str) -> String {
    object
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(fallback)
        .to_owned()
}

fn get_f64(object: &serde_json::Map<String, Value>, key: &str, fallback: f64) -> f64 {
    object.get(key).and_then(Value::as_f64).unwrap_or(fallback)
}

fn get_bool(object: &serde_json::Map<String, Value>, key: &str, fallback: bool) -> bool {
    match object.get(key) {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        _ => fallback,
    }
}

/// Load legacy-compatible completed entries into the registry.
///
/// Returns the serialized history snapshot to use for change detection. A
/// missing file starts with an empty snapshot; a malformed existing file is
/// preserved verbatim until a completed job changes history (matching the
/// legacy controller's safety behavior).
pub fn load_history(path: &Path, jobs: &mut JobRegistry) -> Vec<u8> {
    let content = match fs::read(path) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return serde_json::to_vec(&jobs.history()).unwrap_or_default();
        }
        Err(_) => return serde_json::to_vec(&jobs.history()).unwrap_or_default(),
    };
    let empty_snapshot = || serde_json::to_vec(&jobs.history()).unwrap_or_default();
    if content.len() > 8 * 1024 * 1024 {
        return empty_snapshot();
    }
    let parsed: Value = match serde_json::from_slice(&content) {
        Ok(value) => value,
        Err(_) => return empty_snapshot(),
    };
    let items = match parsed.as_array() {
        Some(items) => items,
        None => return empty_snapshot(),
    };
    for item in items {
        let Some(entry) = HistoryEntry::from_legacy_json(item) else {
            continue;
        };
        if !COMPLETED_STATUSES.contains(&entry.status.as_str()) {
            continue;
        }
        let uid = entry.uid.clone();
        jobs.register(entry, (!uid.is_empty()).then_some(uid.as_str()));
    }
    serde_json::to_vec(&jobs.history()).unwrap_or_default()
}

/// Persist completed history atomically when the bounded snapshot changed.
pub fn persist_history_if_changed(
    path: &Path,
    jobs: &JobRegistry,
    previous: &mut Vec<u8>,
) -> io::Result<bool> {
    let content = serde_json::to_vec(&jobs.history())
        .map_err(|error| io::Error::other(format!("history JSON serialization failed: {error}")))?;
    if content == *previous {
        return Ok(false);
    }
    write_bytes_atomic(path, &content)?;
    *previous = content;
    Ok(true)
}

/// Atomic write matching the controller's temp-file and replace behavior.
pub fn write_bytes_atomic(path: &Path, content: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    fs::create_dir_all(parent)?;
    let temp = temp_path(path, ".tmp");
    if let Err(error) = fs::write(&temp, content) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    if let Err(first) = fs::rename(&temp, path) {
        // Windows/Wine can refuse replacing an existing destination; mirror
        // the legacy MoveFileEx fallback by removing and retrying once.
        if path.exists() {
            let _ = fs::remove_file(path);
            if fs::rename(&temp, path).is_ok() {
                return Ok(());
            }
            let _ = fs::remove_file(&temp);
            return Err(first);
        }
        let _ = fs::remove_file(&temp);
        return Err(first);
    }
    Ok(())
}

pub(crate) fn temp_path(path: &Path, tag: &str) -> std::path::PathBuf {
    let mut name = path.as_os_str().to_os_string();
    // Use a sibling unique enough for concurrent controller/worker threads.
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let serial = COUNTER.fetch_add(1, Ordering::Relaxed);
    name.push(format!(".{tag}.{}.{serial}", std::process::id()));
    std::path::PathBuf::from(name)
}

/// Parse settings with the legacy parser's per-field fallback to the previous
/// settings. Missing fields keep `fallback`; invalid enum/value choices use the
/// controller's normalized defaults where C++ does.
pub fn parse_settings_value(raw: &Value, fallback: &RecorderSettings) -> RecorderSettings {
    let Some(object) = raw.as_object() else {
        return fallback.clone();
    };
    let string_field = |key: &str, current: &str| -> String {
        object
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| current.to_owned())
    };
    let bool_field = |key: &str, current: bool| -> bool {
        match object.get(key) {
            Some(Value::Bool(value)) => *value,
            Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
            _ => current,
        }
    };
    let number_field = |key: &str, current: f64| -> f64 {
        object.get(key).and_then(Value::as_f64).unwrap_or(current)
    };

    let mut result = fallback.clone();
    result.enabled = bool_field("enabled", fallback.enabled);
    let format = string_field("format", &fallback.format);
    result.format = if format == "mkv" { "mkv" } else { "mp4" }.into();
    let encode = string_field("encode", &fallback.encode);
    result.encode = if encode == "encode" { "encode" } else { "copy" }.into();
    let crf = number_field("crf", f64::from(fallback.crf));
    result.crf = (crf as i32).clamp(14, 32) as u8;
    let tail = number_field("tail_sec", f64::from(fallback.tail_sec));
    result.tail_sec = (tail as i32).clamp(0, 30) as u8;
    result.output_dir = string_field("output_dir", &fallback.output_dir);
    result.hud = bool_field("hud", fallback.hud);
    let quality = string_field("quality", &fallback.quality);
    result.quality = match quality.as_str() {
        "leve" | "equilibrado" | "alto" => quality,
        _ => "leve".into(),
    };
    let fps = number_field("fps", f64::from(fallback.fps));
    result.fps = if fps as i32 == 30 { 30 } else { 60 };
    let language = string_field("language", &fallback.language);
    result.language = normalize_language(&language).into();
    result
}

/// Return completed entries newest-first, capped at the legacy limit.
pub fn bounded_history(mut entries: Vec<HistoryEntry>) -> Vec<HistoryEntry> {
    entries.retain(HistoryEntry::is_persistable);
    entries.sort_by(|a, b| b.created_epoch.total_cmp(&a.created_epoch));
    entries.truncate(MAX_HISTORY_ENTRIES);
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_normalization_matches_legacy_controller_bounds() {
        let mut settings = RecorderSettings {
            format: "avi".into(),
            encode: "other".into(),
            crf: 99,
            tail_sec: 90,
            quality: "unknown".into(),
            fps: 24,
            language: "PT_br".into(),
            ..RecorderSettings::default()
        };
        settings.normalize();
        assert_eq!(settings.format, "mp4");
        assert_eq!(settings.encode, "copy");
        assert_eq!(settings.crf, 32);
        assert_eq!(settings.tail_sec, 30);
        assert_eq!(settings.quality, "leve");
        assert_eq!(settings.fps, 60);
        assert_eq!(settings.language, "pt-BR");
    }

    #[test]
    fn raw_settings_parser_keeps_fallback_fields_and_clamps_like_cpp() {
        let fallback = RecorderSettings {
            enabled: false,
            format: "mkv".into(),
            encode: "encode".into(),
            crf: 22,
            tail_sec: 4,
            output_dir: "/previous".into(),
            hud: false,
            quality: "alto".into(),
            fps: 30,
            language: "pt-BR".into(),
        };
        let parsed = parse_settings_value(
            &serde_json::json!({"crf": 99, "tail_sec": -5, "quality": "invalid", "format": "avi"}),
            &fallback,
        );
        assert!(!parsed.enabled);
        assert_eq!(parsed.crf, 32);
        assert_eq!(parsed.tail_sec, 0);
        assert_eq!(parsed.quality, "leve");
        assert_eq!(parsed.format, "mp4");
        assert_eq!(parsed.encode, "encode");
        assert_eq!(parsed.output_dir, "/previous");
        assert_eq!(parsed.fps, 30);
        assert_eq!(parsed.language, "pt-BR");
        // Missing/non-object raw keeps the whole fallback unchanged.
        assert_eq!(
            parse_settings_value(&serde_json::json!(null), &fallback),
            fallback
        );
    }

    #[test]
    fn history_filters_incomplete_and_test_jobs_then_sorts_newest_first() {
        let entries = vec![
            HistoryEntry {
                job: "old".into(),
                status: "ok".into(),
                created_epoch: 1.0,
                ..Default::default()
            },
            HistoryEntry {
                job: "test".into(),
                kind: "test".into(),
                status: "ok".into(),
                created_epoch: 9.0,
                ..Default::default()
            },
            HistoryEntry {
                job: "active".into(),
                status: "recording".into(),
                created_epoch: 10.0,
                ..Default::default()
            },
            HistoryEntry {
                job: "new".into(),
                status: "partial".into(),
                created_epoch: 5.0,
                ..Default::default()
            },
        ];
        let history = bounded_history(entries);
        assert_eq!(
            history
                .iter()
                .map(|entry| entry.job.as_str())
                .collect::<Vec<_>>(),
            ["new", "old"]
        );
    }

    #[test]
    fn history_is_capped_at_forty_entries() {
        let entries = (0..45)
            .map(|index| HistoryEntry {
                job: format!("job-{index}"),
                status: "ok".into(),
                created_epoch: index as f64,
                ..Default::default()
            })
            .collect();
        let history = bounded_history(entries);
        assert_eq!(history.len(), MAX_HISTORY_ENTRIES);
        assert_eq!(history[0].job, "job-44");
        assert_eq!(history[39].job, "job-5");
    }

    #[test]
    fn legacy_loader_preserves_uid_and_applies_cpp_defaults() {
        let value = serde_json::json!({
            "job": "series-a",
            "_uid": "custom-uid",
            "status": "ok",
            "created_epoch": 10.5,
            "finished_epoch": null,
            "chara_name": "not-an-array",
            "reps": {"ignored": true}
        });
        let entry = HistoryEntry::from_legacy_json(&value).expect("entry parses");
        assert_eq!(entry.uid, "custom-uid");
        assert_eq!(entry.kind, "match");
        assert_eq!(entry.finished_epoch, 10.5);
        assert!(entry.chara_name.is_empty());
        assert!(entry.reps.is_empty());

        let value = serde_json::json!({"job": "series-b", "status": "ok", "created_epoch": 3.5});
        let entry = HistoryEntry::from_legacy_json(&value).expect("entry parses");
        assert_eq!(entry.uid, "series-b:3.500");
        let serialized = serde_json::to_value(&entry).unwrap();
        assert!(serialized.get("_uid").is_none());
    }

    #[test]
    fn history_loader_repairs_duplicate_uids_and_rejects_incomplete_rows() {
        let dir = std::env::temp_dir().join(format!(
            "match-recorder-history-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.json");
        let data = serde_json::json!([
            {"job": "one", "_uid": "shared", "status": "ok", "created_epoch": 1},
            {"job": "two", "_uid": "shared", "status": "partial", "created_epoch": 2},
            {"job": "active", "_uid": "active", "status": "recording", "created_epoch": 3},
            {"job": "", "_uid": "empty", "status": "ok", "created_epoch": 4}
        ]);
        fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        let mut jobs = JobRegistry::default();
        let snapshot = load_history(&path, &mut jobs);
        assert_eq!(jobs.entries().len(), 2);
        assert_eq!(jobs.entries()[0].uid, "shared");
        assert_eq!(jobs.entries()[1].uid, "shared#1");
        assert_eq!(snapshot, serde_json::to_vec(&jobs.history()).unwrap());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn malformed_history_is_not_rewritten_until_completed_history_changes() {
        let dir = std::env::temp_dir().join(format!(
            "match-recorder-history-bad-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.json");
        fs::write(&path, b"{broken").unwrap();
        let mut jobs = JobRegistry::default();
        let mut snapshot = load_history(&path, &mut jobs);
        assert_eq!(snapshot, b"[]");
        assert!(!persist_history_if_changed(&path, &jobs, &mut snapshot).unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"{broken");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn history_json_keeps_the_existing_field_names() {
        let entry = HistoryEntry {
            job: "series-a".into(),
            status: "ok".into(),
            created_epoch: 100.0,
            rep_name: "round.rep".into(),
            out_width: 1280,
            out_height: 720,
            ..Default::default()
        };
        let value = serde_json::to_value(entry).expect("history entry serializes");
        assert_eq!(value["job"], "series-a");
        assert_eq!(value["created_epoch"], 100.0);
        assert_eq!(value["rep_name"], "round.rep");
        assert_eq!(value["out_width"], 1280);
        assert_eq!(value["out_height"], 720);
    }
}
