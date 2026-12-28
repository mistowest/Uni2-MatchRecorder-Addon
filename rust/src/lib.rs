//! Platform-independent domain core for the Match Recorder rewrite.

pub mod host;
pub mod history;
pub mod protocol;
pub mod session;

pub use host::{CommandResult, HostConfig, HostState, JobSummary, ReplaySummary};
pub use history::{bounded_history, normalize_language, HistoryEntry, MAX_HISTORY_ENTRIES};
pub use protocol::{
    ActiveSession, EventPayload, IpcCommand, IpcEvent, IpcEventKind, IpcState, RecorderSettings,
};
pub use session::{ApplyOutcome, RecorderSession, SessionPhase};
