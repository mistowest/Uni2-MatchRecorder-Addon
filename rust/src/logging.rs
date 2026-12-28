//! Controller log emission with a native host sink hook.
//!
//! The legacy C++ controller logged through `LogInfo`/`LogWarn`/`LogError`
//! (`native/src/util.cpp`), which serialized writes, prefixed timestamps with
//! millisecond precision and forwarded `[MatchRecorder] ...` lines to the host
//! callback. The native crate installs its logger here so controller logs and
//! media logs share one mutex, one file and one host channel.

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::Mutex;

use crate::platform::{local_time_stamp, now_unix_double, PlatformEnv};

pub type LogSink = fn(i32, &str);

static LOG_SINK: Mutex<Option<LogSink>> = Mutex::new(None);
static FALLBACK_LOCK: Mutex<()> = Mutex::new(());

/// Install (or clear) the process-wide controller log sink.
pub fn set_log_sink(sink: Option<LogSink>) {
    if let Ok(mut guard) = LOG_SINK.lock() {
        *guard = sink;
    }
}

pub fn log(env: &PlatformEnv, level: i32, message: &str) {
    let sink = LOG_SINK.lock().ok().and_then(|guard| *guard);
    if let Some(sink) = sink {
        sink(level, message);
        return;
    }

    let _guard = FALLBACK_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let path = env.log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let now = now_unix_double();
    let seconds = now.trunc() as i64;
    let millis = ((now.fract() * 1000.0).round() as i64).clamp(0, 999);
    let clock = local_time_stamp(seconds, "%H:%M:%S");
    let prefix = match level {
        2 => "ERROR ",
        1 => "WARN ",
        _ => "",
    };
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = write!(file, "[{clock}.{millis:03}] {prefix}{message}\r\n");
    }
}
