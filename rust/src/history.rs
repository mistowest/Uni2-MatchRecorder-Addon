//! Persistent recording history and settings normalization.
//!
//! These types mirror the existing native controller's history.json contract.

use serde::{Deserialize, Serialize};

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
        }
    }
}

impl HistoryEntry {
    pub fn is_persistable(&self) -> bool {
        !self.job.is_empty()
            && self.kind != "test"
            && COMPLETED_STATUSES.contains(&self.status.as_str())
    }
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
