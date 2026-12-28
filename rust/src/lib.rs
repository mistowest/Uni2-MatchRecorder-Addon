//! Platform-independent domain core for the Match Recorder rewrite.

pub mod history;
pub mod host;
pub mod jobs;
pub mod protocol;
pub mod session;

pub use history::{bounded_history, normalize_language, HistoryEntry, MAX_HISTORY_ENTRIES};
pub use host::{CommandResult, HostConfig, HostState, JobSummary, ReplaySummary};
pub use jobs::{JobRegistry, ManagedJob};
pub use protocol::{
    ActiveSession, EventPayload, IpcCommand, IpcEvent, IpcEventKind, IpcState, RecorderSettings,
};
pub use session::{ApplyOutcome, RecorderSession, SessionPhase};
