//! In-memory job registry migrated from the legacy native controller.

use crate::history::{bounded_history, HistoryEntry};
use crate::protocol::RecorderSettings;

#[derive(Debug, Clone, PartialEq)]
pub struct ManagedJob {
    pub uid: String,
    pub entry: HistoryEntry,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct JobRegistry {
    jobs: Vec<ManagedJob>,
    uid_counter: u64,
}

impl JobRegistry {
    pub fn create(
        &mut self,
        job: impl Into<String>,
        kind: impl Into<String>,
        settings: &RecorderSettings,
        now_epoch: f64,
    ) -> &ManagedJob {
        let job = job.into();
        let entry = HistoryEntry {
            job: job.clone(),
            kind: kind.into(),
            status: "recording".into(),
            title: job.clone(),
            format: settings.format.clone(),
            encode: settings.encode.clone(),
            crf: i32::from(settings.crf),
            profile: settings.quality.clone(),
            created_epoch: now_epoch,
            finished_epoch: 0.0,
            ..HistoryEntry::default()
        };
        let uid = self.unique_uid(&format!("{job}:{now_epoch:.3}"));
        self.jobs.push(ManagedJob { uid, entry });
        self.jobs.last().expect("job was just inserted")
    }

    pub fn register(&mut self, entry: HistoryEntry, requested_uid: Option<&str>) -> &ManagedJob {
        let fallback_uid = format!("{}:{:.3}", entry.job, entry.created_epoch);
        let requested = requested_uid
            .filter(|uid| !uid.is_empty())
            .map(str::to_owned)
            .or_else(|| (!entry.uid.is_empty()).then(|| entry.uid.clone()))
            .unwrap_or(fallback_uid);
        let uid = self.unique_uid(&requested);
        self.jobs.push(ManagedJob { uid, entry });
        self.jobs.last().expect("job was just inserted")
    }

    pub fn find_by_uid(&self, uid: &str) -> Option<&ManagedJob> {
        self.jobs.iter().find(|job| job.uid == uid)
    }

    pub fn find_by_uid_mut(&mut self, uid: &str) -> Option<&mut ManagedJob> {
        self.jobs.iter_mut().find(|job| job.uid == uid)
    }

    pub fn find_by_job_kind_mut(&mut self, job: &str, kind: &str) -> Option<&mut ManagedJob> {
        self.jobs
            .iter_mut()
            .find(|managed| managed.entry.job == job && managed.entry.kind == kind)
    }

    /// Retains the legacy controller's first matching job/kind behavior.
    pub fn find_by_job_kind(&self, job: &str, kind: &str) -> Option<&ManagedJob> {
        self.jobs
            .iter()
            .find(|managed| managed.entry.job == job && managed.entry.kind == kind)
    }

    pub fn remove_by_uid(&mut self, uid: &str) -> bool {
        let before = self.jobs.len();
        self.jobs.retain(|managed| managed.uid != uid);
        self.jobs.len() != before
    }

    pub fn entries(&self) -> &[ManagedJob] {
        &self.jobs
    }

    pub fn history(&self) -> Vec<HistoryEntry> {
        bounded_history(
            self.jobs
                .iter()
                .map(|managed| managed.entry.clone())
                .collect(),
        )
    }

    /// Host IPC includes active entries, unlike persistent history.
    pub fn latest(&self, limit: usize) -> Vec<HistoryEntry> {
        let mut entries: Vec<_> = self
            .jobs
            .iter()
            .map(|managed| managed.entry.clone())
            .collect();
        entries.sort_by(|a, b| b.created_epoch.total_cmp(&a.created_epoch));
        entries.truncate(limit);
        entries
    }

    fn unique_uid(&mut self, base: &str) -> String {
        if !self.jobs.iter().any(|job| job.uid == base) {
            return base.to_owned();
        }
        loop {
            self.uid_counter += 1;
            let candidate = format!("{base}#{}", self.uid_counter);
            if !self.jobs.iter().any(|job| job.uid == candidate) {
                return candidate;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn completed(job: &str, created_epoch: f64) -> HistoryEntry {
        HistoryEntry {
            job: job.into(),
            status: "ok".into(),
            created_epoch,
            ..HistoryEntry::default()
        }
    }

    #[test]
    fn create_matches_legacy_recording_entry_defaults() {
        let mut registry = JobRegistry::default();
        let managed = registry.create("series-a", "match", &RecorderSettings::default(), 100.125);

        assert_eq!(managed.uid, "series-a:100.125");
        assert_eq!(managed.entry.status, "recording");
        assert_eq!(managed.entry.title, "series-a");
        assert_eq!(managed.entry.format, "mp4");
        assert_eq!(managed.entry.encode, "copy");
        assert_eq!(managed.entry.crf, 20);
        assert_eq!(managed.entry.profile, "leve");
        assert_eq!(managed.entry.finished_epoch, 0.0);
    }

    #[test]
    fn duplicate_job_ids_receive_distinct_stable_entry_ids() {
        let mut registry = JobRegistry::default();
        let first = registry
            .create("series-a", "match", &RecorderSettings::default(), 100.0)
            .uid
            .clone();
        let second = registry
            .create("series-a", "match", &RecorderSettings::default(), 100.0)
            .uid
            .clone();

        assert_eq!(first, "series-a:100.000");
        assert_eq!(second, "series-a:100.000#1");
        assert!(registry.find_by_uid(&first).is_some());
        assert!(registry.find_by_uid(&second).is_some());
    }

    #[test]
    fn registration_repairs_duplicate_loaded_uids() {
        let mut registry = JobRegistry::default();
        registry.register(completed("one", 10.0), Some("shared"));
        let second = registry
            .register(completed("two", 11.0), Some("shared"))
            .uid
            .clone();

        assert_eq!(second, "shared#1");
    }

    #[test]
    fn lookup_by_job_and_kind_preserves_insertion_order() {
        let mut registry = JobRegistry::default();
        registry.create("series-a", "match", &RecorderSettings::default(), 10.0);
        registry.create("series-a", "test", &RecorderSettings::default(), 11.0);

        assert_eq!(
            registry
                .find_by_job_kind("series-a", "match")
                .unwrap()
                .entry
                .status,
            "recording"
        );
        assert!(registry.find_by_job_kind("series-a", "missing").is_none());
    }

    #[test]
    fn history_and_host_projection_keep_distinct_filtering_rules() {
        let mut registry = JobRegistry::default();
        registry.register(completed("old", 1.0), None);
        registry.register(
            HistoryEntry {
                job: "active".into(),
                status: "recording".into(),
                created_epoch: 3.0,
                ..HistoryEntry::default()
            },
            None,
        );
        registry.register(completed("new", 2.0), None);
        registry.register(
            HistoryEntry {
                job: "test".into(),
                kind: "test".into(),
                status: "ok".into(),
                created_epoch: 4.0,
                ..HistoryEntry::default()
            },
            None,
        );

        let history = registry.history();
        assert_eq!(
            history
                .iter()
                .map(|entry| entry.job.as_str())
                .collect::<Vec<_>>(),
            ["new", "old"]
        );

        let latest = registry.latest(2);
        assert_eq!(
            latest
                .iter()
                .map(|entry| entry.job.as_str())
                .collect::<Vec<_>>(),
            ["test", "active"]
        );
    }

    #[test]
    fn mutable_lookup_updates_the_registered_entry() {
        let mut registry = JobRegistry::default();
        let uid = registry
            .create("series-a", "match", &RecorderSettings::default(), 10.0)
            .uid
            .clone();

        registry.find_by_uid_mut(&uid).unwrap().entry.status = "finalizing".into();

        assert_eq!(
            registry.find_by_uid(&uid).unwrap().entry.status,
            "finalizing"
        );
    }
}
