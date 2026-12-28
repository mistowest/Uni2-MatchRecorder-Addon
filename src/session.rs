//! Deterministic series lifecycle. Side effects are returned as outcomes and
//! performed by the host adapter, never from this state machine.

use thiserror::Error;

use crate::protocol::{IpcEvent, IpcEventKind};

const MAX_EVENT_AGE_SECONDS: u64 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionPhase {
    #[default]
    Idle,
    Capturing,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecorderSession {
    pub phase: SessionPhase,
    pub active_job: Option<String>,
    pub offline: bool,
    pub match_active: bool,
    pub match_index: u32,
    pub matches_started: u32,
    pub matches_ended: u32,
    pub last_event_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyOutcome {
    IgnoredDuplicate,
    IgnoredStale,
    IgnoredUnrelatedJob,
    Prepared,
    Replaced {
        previous_job: String,
        new_job: String,
    },
    MatchStarted {
        match_index: u32,
    },
    MatchEnded {
        match_index: u32,
    },
    ReplayOnly,
    Finalize {
        job: String,
        reason: Option<String>,
    },
    Aborted {
        job: String,
    },
    Noop,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SessionError {
    #[error("event has no job identifier")]
    MissingJob,
}

impl RecorderSession {
    /// Apply one IPC event. now_epoch is Unix time in seconds.
    ///
    /// Ended events bypass the age check because they may carry a replay that
    /// still needs to be copied after a delayed IPC write.
    pub fn apply(
        &mut self,
        event: &IpcEvent,
        now_epoch: u64,
    ) -> Result<ApplyOutcome, SessionError> {
        if event.id <= self.last_event_id {
            return Ok(ApplyOutcome::IgnoredDuplicate);
        }

        if event.kind != IpcEventKind::Ended
            && event.time > 0
            && now_epoch.saturating_sub(event.time) > MAX_EVENT_AGE_SECONDS
        {
            self.last_event_id = event.id;
            return Ok(ApplyOutcome::IgnoredStale);
        }

        self.last_event_id = event.id;

        match event.kind {
            IpcEventKind::Prepare => {
                let new_job = required_job(event)?;
                if self.active_job.as_deref() == Some(new_job.as_str()) {
                    self.offline = event.payload.offline;
                    return Ok(ApplyOutcome::Noop);
                }

                let previous_job = self.active_job.replace(new_job.clone());
                self.phase = SessionPhase::Capturing;
                self.offline = event.payload.offline;
                self.match_active = false;
                self.match_index = 0;
                self.matches_started = 0;
                self.matches_ended = 0;

                Ok(match previous_job {
                    Some(previous_job) => ApplyOutcome::Replaced {
                        previous_job,
                        new_job,
                    },
                    None => ApplyOutcome::Prepared,
                })
            }
            IpcEventKind::Started => {
                if !self.is_active_job(&event.job) {
                    return Ok(ApplyOutcome::IgnoredUnrelatedJob);
                }
                let index = event.payload.match_index.unwrap_or(self.match_index + 1);
                self.match_index = index;
                self.match_active = true;
                self.matches_started = self.matches_started.max(index);
                self.offline = event.payload.offline;
                Ok(ApplyOutcome::MatchStarted { match_index: index })
            }
            IpcEventKind::Ended => {
                if !self.is_active_job(&event.job) {
                    let has_replay = event
                        .payload
                        .rep_name
                        .as_deref()
                        .is_some_and(|name| !name.is_empty());
                    return Ok(if has_replay {
                        ApplyOutcome::ReplayOnly
                    } else {
                        ApplyOutcome::Noop
                    });
                }
                let index = event.payload.match_index.unwrap_or(self.match_index);
                self.match_index = self.match_index.max(index);
                self.matches_ended = self.matches_ended.max(index);
                self.match_active = false;
                Ok(ApplyOutcome::MatchEnded { match_index: index })
            }
            IpcEventKind::Finish => {
                if !self.is_active_job(&event.job) {
                    return Ok(ApplyOutcome::IgnoredUnrelatedJob);
                }
                let job = self.active_job.take().expect("active job was checked");
                self.reset_capture();
                Ok(ApplyOutcome::Finalize {
                    job,
                    reason: event.payload.reason.clone(),
                })
            }
            IpcEventKind::Shutdown => {
                let Some(job) = self.active_job.take() else {
                    self.reset_capture();
                    return Ok(ApplyOutcome::Noop);
                };
                self.reset_capture();
                Ok(ApplyOutcome::Finalize {
                    job,
                    reason: event.payload.reason.clone(),
                })
            }
            IpcEventKind::Abort => {
                if !self.is_active_job(&event.job) {
                    return Ok(ApplyOutcome::IgnoredUnrelatedJob);
                }
                let job = self.active_job.take().expect("active job was checked");
                self.reset_capture();
                Ok(ApplyOutcome::Aborted { job })
            }
            IpcEventKind::Unknown => Ok(ApplyOutcome::Noop),
        }
    }

    fn is_active_job(&self, job: &str) -> bool {
        !job.is_empty() && self.active_job.as_deref() == Some(job)
    }

    fn reset_capture(&mut self) {
        self.phase = SessionPhase::Idle;
        self.active_job = None;
        self.offline = false;
        self.match_active = false;
        self.match_index = 0;
        self.matches_started = 0;
        self.matches_ended = 0;
    }
}

fn required_job(event: &IpcEvent) -> Result<String, SessionError> {
    if event.job.is_empty() {
        Err(SessionError::MissingJob)
    } else {
        Ok(event.job.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::EventPayload;

    fn event(id: u64, kind: IpcEventKind, job: &str, payload: EventPayload) -> IpcEvent {
        IpcEvent {
            id,
            kind,
            job: job.into(),
            clock: 0.0,
            time: 1_000,
            payload,
        }
    }

    #[test]
    fn one_capture_spans_multiple_matches() {
        let mut session = RecorderSession::default();
        let prepare = event(
            1,
            IpcEventKind::Prepare,
            "series-a",
            EventPayload::default(),
        );
        let started_1 = event(
            2,
            IpcEventKind::Started,
            "series-a",
            EventPayload {
                match_index: Some(1),
                ..Default::default()
            },
        );
        let ended_1 = event(3, IpcEventKind::Ended, "series-a", EventPayload::default());
        let started_2 = event(
            4,
            IpcEventKind::Started,
            "series-a",
            EventPayload {
                match_index: Some(2),
                ..Default::default()
            },
        );
        let finish = event(
            5,
            IpcEventKind::Finish,
            "series-a",
            EventPayload {
                reason: Some("returned to lobby".into()),
                ..Default::default()
            },
        );

        assert_eq!(
            session.apply(&prepare, 1_000).unwrap(),
            ApplyOutcome::Prepared
        );
        assert_eq!(
            session.apply(&started_1, 1_000).unwrap(),
            ApplyOutcome::MatchStarted { match_index: 1 }
        );
        assert_eq!(
            session.apply(&ended_1, 1_000).unwrap(),
            ApplyOutcome::MatchEnded { match_index: 1 }
        );
        assert_eq!(
            session.apply(&started_2, 1_000).unwrap(),
            ApplyOutcome::MatchStarted { match_index: 2 }
        );
        assert_eq!(session.matches_started, 2);
        assert_eq!(session.matches_ended, 1);
        assert_eq!(
            session.apply(&finish, 1_000).unwrap(),
            ApplyOutcome::Finalize {
                job: "series-a".into(),
                reason: Some("returned to lobby".into()),
            }
        );
        assert_eq!(session.phase, SessionPhase::Idle);
    }

    #[test]
    fn ended_count_tracks_match_index_not_event_count() {
        let mut session = RecorderSession::default();
        let prepare = event(
            1,
            IpcEventKind::Prepare,
            "series-a",
            EventPayload::default(),
        );
        let ended = event(
            2,
            IpcEventKind::Ended,
            "series-a",
            EventPayload {
                match_index: Some(3),
                ..Default::default()
            },
        );
        session.apply(&prepare, 1_000).unwrap();
        session.apply(&ended, 1_000).unwrap();
        assert_eq!(session.matches_ended, 3);
    }

    #[test]
    fn stale_events_are_ignored_but_ended_is_preserved_for_replay_recovery() {
        let mut session = RecorderSession::default();
        let stale_prepare = event(
            1,
            IpcEventKind::Prepare,
            "series-a",
            EventPayload::default(),
        );
        let orphan_replay = event(
            2,
            IpcEventKind::Ended,
            "orphan",
            EventPayload {
                rep_name: Some("orphan.rep".into()),
                ..Default::default()
            },
        );

        assert_eq!(
            session.apply(&stale_prepare, 1_100).unwrap(),
            ApplyOutcome::IgnoredStale
        );
        assert_eq!(
            session.apply(&orphan_replay, 1_100).unwrap(),
            ApplyOutcome::ReplayOnly
        );
    }

    #[test]
    fn offline_ended_without_a_replay_is_not_a_replay_only_job() {
        let mut session = RecorderSession::default();
        let ended = event(
            1,
            IpcEventKind::Ended,
            "offline-job",
            EventPayload {
                offline: true,
                ..Default::default()
            },
        );
        assert_eq!(session.apply(&ended, 1_000).unwrap(), ApplyOutcome::Noop);
    }

    #[test]
    fn duplicate_event_ids_are_idempotent() {
        let mut session = RecorderSession::default();
        let prepare = event(
            1,
            IpcEventKind::Prepare,
            "series-a",
            EventPayload::default(),
        );
        assert_eq!(
            session.apply(&prepare, 1_000).unwrap(),
            ApplyOutcome::Prepared
        );
        assert_eq!(
            session.apply(&prepare, 1_000).unwrap(),
            ApplyOutcome::IgnoredDuplicate
        );
    }

    #[test]
    fn abort_discards_the_active_capture() {
        let mut session = RecorderSession::default();
        let prepare = event(
            1,
            IpcEventKind::Prepare,
            "series-a",
            EventPayload::default(),
        );
        let abort = event(2, IpcEventKind::Abort, "series-a", EventPayload::default());
        session.apply(&prepare, 1_000).unwrap();
        assert_eq!(
            session.apply(&abort, 1_000).unwrap(),
            ApplyOutcome::Aborted {
                job: "series-a".into()
            }
        );
        assert_eq!(session.phase, SessionPhase::Idle);
    }

    #[test]
    fn a_new_series_reports_the_previous_job_for_finalization() {
        let mut session = RecorderSession::default();
        let first = event(
            1,
            IpcEventKind::Prepare,
            "series-a",
            EventPayload::default(),
        );
        let second = event(
            2,
            IpcEventKind::Prepare,
            "series-b",
            EventPayload::default(),
        );
        session.apply(&first, 1_000).unwrap();
        assert_eq!(
            session.apply(&second, 1_000).unwrap(),
            ApplyOutcome::Replaced {
                previous_job: "series-a".into(),
                new_job: "series-b".into(),
            }
        );
        assert_eq!(session.active_job.as_deref(), Some("series-b"));
    }

    #[test]
    fn finish_for_an_unrelated_job_cannot_stop_the_active_series() {
        let mut session = RecorderSession::default();
        let prepare = event(
            1,
            IpcEventKind::Prepare,
            "series-a",
            EventPayload::default(),
        );
        let finish = event(2, IpcEventKind::Finish, "series-b", EventPayload::default());
        session.apply(&prepare, 1_000).unwrap();
        assert_eq!(
            session.apply(&finish, 1_000).unwrap(),
            ApplyOutcome::IgnoredUnrelatedJob
        );
        assert_eq!(session.active_job.as_deref(), Some("series-a"));
    }
}
