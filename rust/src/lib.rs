//! Platform-independent domain core for the Match Recorder rewrite.

pub mod controller;
pub mod history;
pub mod host;
pub mod i18n;
pub mod jobs;
pub mod logging;
pub mod media;
pub mod platform;
pub mod protocol;
pub mod session;

pub use controller::{
    Controller, FinalizeExecution, FinalizeReport, FinalizeTask, FinalizeWork, StateApply,
};
pub use history::{
    bounded_history, normalize_language, parse_settings_value, HistoryEntry, MAX_HISTORY_ENTRIES,
};
pub use host::{CommandResult, HostConfig, HostState, JobSummary};
pub use i18n::{format_for as format_text_for, translate_for, TextArg};
pub use jobs::{JobRegistry, ManagedJob};
pub use media::{
    CaptureConfig, CaptureResult, CaptureSession, MediaBackend, MediaInfo, UnavailableMediaBackend,
};
pub use platform::PlatformEnv;
pub use protocol::{
    ActiveSession, EventPayload, IpcCommand, IpcEvent, IpcEventKind, IpcState, RecorderSettings,
};
pub use session::{ApplyOutcome, RecorderSession, SessionPhase};
