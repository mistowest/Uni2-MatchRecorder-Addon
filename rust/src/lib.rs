//! Platform-independent domain core for the Match Recorder rewrite.

pub mod host;
pub mod protocol;
pub mod session;

pub use host::{CommandResult, HostConfig, HostState, JobSummary, ReplaySummary};
pub use protocol::{
    ActiveSession, EventPayload, IpcCommand, IpcEvent, IpcEventKind, IpcState, RecorderSettings,
};
pub use session::{ApplyOutcome, RecorderSession, SessionPhase};
