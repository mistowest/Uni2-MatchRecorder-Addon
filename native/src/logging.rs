//! Host + `work/native.log` logger preserving the original log format.

#![allow(dead_code)]

use std::ffi::c_char;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use match_recorder_core::platform::join_path;

use crate::host_ptr;

pub const LOG_INFO: i32 = 0;
pub const LOG_WARN: i32 = 1;
pub const LOG_ERROR: i32 = 2;

static WORK_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
static LOG_LOCK: Mutex<()> = Mutex::new(());

pub fn init(work_dir: &Path) {
    let _ = std::fs::create_dir_all(work_dir);
    // Matches UtilInit: rotate native.log once it grows past 2 MiB.
    let log_path = join_path(work_dir, "native.log");
    if let Ok(meta) = std::fs::metadata(&log_path) {
        if meta.len() > 2 * 1024 * 1024 {
            let old_path = join_path(work_dir, "native.old.log");
            let _ = std::fs::remove_file(&old_path);
            let _ = std::fs::rename(&log_path, &old_path);
        }
    }
    if let Ok(mut guard) = WORK_DIR.lock() {
        *guard = Some(work_dir.to_path_buf());
    }
}

fn timestamp_prefix() -> String {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLocalTime(out: *mut SystemTime);
        }
        let mut st = SystemTime {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        unsafe {
            GetLocalTime(&mut st);
        }
        format!(
            "[{:02}:{:02}:{:02}.{:03}] ",
            st.hour, st.minute, st.second, st.milliseconds
        )
    }
    #[cfg(not(windows))]
    {
        let now = match_recorder_core::platform::now_unix_double();
        let seconds = now.trunc() as i64;
        let millis = ((now.fract() * 1000.0).round() as i64).clamp(0, 999);
        let clock = match_recorder_core::platform::local_time_stamp(seconds, "%H:%M:%S");
        format!("[{clock}.{millis:03}] ")
    }
}

fn level_prefix(level: i32) -> &'static str {
    match level {
        LOG_ERROR => "ERROR ",
        LOG_WARN => "WARN ",
        _ => "",
    }
}

pub fn log(level: i32, message: &str) {
    let _guard = LOG_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
    let line = format!(
        "{}{}{}\r\n",
        timestamp_prefix(),
        level_prefix(level),
        message
    );
    let log_path = WORK_DIR
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
        .map(|dir| join_path(&dir, "native.log"));
    if let Some(path) = log_path {
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = file.write_all(line.as_bytes());
        }
    }

    let host = host_ptr();
    if host.is_null() {
        return;
    }
    let host = unsafe { &*host };
    if let Some(callback) = host.log {
        let mut bytes = Vec::with_capacity(message.len() + 20);
        bytes.extend_from_slice(b"[MatchRecorder] ");
        bytes.extend(
            message
                .as_bytes()
                .iter()
                .copied()
                .take_while(|byte| *byte != 0),
        );
        bytes.push(0);
        unsafe {
            callback(level, bytes.as_ptr().cast::<c_char>());
        }
    }
}

pub fn info(message: &str) {
    log(LOG_INFO, message);
}

pub fn warn(message: &str) {
    log(LOG_WARN, message);
}

pub fn error(message: &str) {
    log(LOG_ERROR, message);
}
