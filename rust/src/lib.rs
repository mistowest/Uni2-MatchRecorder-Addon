//! Platform-independent domain core for the Match Recorder rewrite.

pub mod protocol;
pub mod session;

pub use protocol::{IpcEvent, IpcEventKind, IpcState, RecorderSettings};
pub use session::{ApplyOutcome, RecorderSession, SessionPhase};
