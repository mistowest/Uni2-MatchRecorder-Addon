//! Filesystem and path helpers compatible with the legacy native controller.
//!
//! Paths are kept as normal [`PathBuf`] values. The controller stores display
//! paths in job entries and converts them back to internal paths when opening
//! files, preserving the Wine drive-path behavior of the original controller.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::raw::{c_char, c_void};
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::history::write_bytes_atomic;

pub const CONFIG_SECTION: &str = "MatchRecorder";
pub const NATIVE_VERSION: &str = "1.3.0";

#[derive(Debug, Clone)]
pub struct PlatformEnv {
    pub is_wine: bool,
    pub wine_home: String,
    pub home_dir: PathBuf,
    pub videos_dir: PathBuf,
    pub addon_dir: PathBuf,
    pub ipc_dir: PathBuf,
    pub work_dir: PathBuf,
    pub replay_dir: PathBuf,
}

impl PlatformEnv {
    /// Build the runtime environment for the native host. On non-Windows test
    /// hosts this falls back to HOME/XDG-style paths.
    pub fn from_host(addon_dir: PathBuf, replay_dir: PathBuf, is_wine: bool) -> Self {
        let (home_dir, videos_dir, wine_home) = host_directories(is_wine);
        let addon_dir = path_from_host_text("Z:\\", &addon_dir);
        Self::with_dirs(
            addon_dir, replay_dir, is_wine, wine_home, home_dir, videos_dir,
        )
    }

    pub fn with_dirs(
        addon_dir: PathBuf,
        replay_dir: PathBuf,
        is_wine: bool,
        wine_home: String,
        home_dir: PathBuf,
        videos_dir: PathBuf,
    ) -> Self {
        let ipc_dir = join_path(&addon_dir, "ipc");
        let work_dir = join_path(&addon_dir, "work");
        Self {
            is_wine,
            wine_home,
            home_dir,
            videos_dir,
            addon_dir,
            ipc_dir,
            work_dir,
            replay_dir,
        }
    }

    pub fn state_path(&self) -> PathBuf {
        join_path(&self.ipc_dir, "state.json")
    }

    pub fn host_path(&self) -> PathBuf {
        join_path(&self.ipc_dir, "host.json")
    }

    pub fn history_path(&self) -> PathBuf {
        join_path(&self.work_dir, "history.json")
    }

    pub fn log_path(&self) -> PathBuf {
        join_path(&self.work_dir, "native.log")
    }

    pub fn default_output_dir(&self) -> PathBuf {
        let suffix = Path::new("UNI2-Recordings");
        if self.is_wine {
            PathBuf::from(join_wine(
                &join_wine(&self.wine_home, "Videos"),
                "UNI2-Recordings",
            ))
        } else {
            self.videos_dir.join(suffix)
        }
    }

    /// Convert a user setting to an internal path (no default fallback).
    pub fn internal_path(&self, user_path: &str) -> PathBuf {
        let trimmed = trim_ascii(user_path);
        if trimmed.is_empty() {
            return PathBuf::new();
        }
        if self.is_wine {
            return PathBuf::from(self.internal_wine_string(trimmed));
        }
        let expanded = expand_home(trimmed, &self.home_dir);
        let path = PathBuf::from(&expanded);
        let absolute = if cfg!(windows) {
            is_windows_absolute(&expanded)
        } else {
            path.is_absolute()
        };
        if absolute {
            path
        } else {
            join_path(&self.home_dir, &path.to_string_lossy())
        }
    }

    /// Resolve the configured output directory with the same defaults,
    /// expansion and Wine drive mapping as the legacy ResolveOutputDir helper.
    pub fn resolve_output_dir(&self, raw_user_setting: &str) -> PathBuf {
        let trimmed = trim_ascii(raw_user_setting);
        if trimmed.is_empty() {
            return self.default_output_dir();
        }
        let mut path = self.internal_path(trimmed);
        if path.as_os_str().is_empty() {
            path = self.default_output_dir();
        }
        trim_trailing_separators(path)
    }

    /// Convert an internal path to the path string exposed to Lua.
    pub fn display_path(&self, internal_path: &Path) -> String {
        let text = internal_path.to_string_lossy();
        if self.is_wine && is_wine_z_path(&text) {
            let rest = &text[3..];
            let mut out = String::with_capacity(rest.len() + 1);
            out.push('/');
            out.push_str(&rest.replace('\\', "/"));
            return out;
        }
        text.into_owned()
    }

    fn internal_wine_string(&self, user_path: &str) -> String {
        let normalized = user_path.replace('/', "\\");
        let expanded = if normalized == "~" {
            self.wine_home.clone()
        } else if let Some(rest) = normalized.strip_prefix("~\\") {
            join_wine(&self.wine_home, rest)
        } else if normalized.starts_with('\\') && !normalized.starts_with("\\\\") {
            format!("Z:{normalized}")
        } else if is_windows_absolute(&normalized) {
            normalized
        } else {
            join_wine(&self.wine_home, &normalized)
        };
        trim_trailing_separators(PathBuf::from(expanded))
            .to_string_lossy()
            .into_owned()
    }
}

fn host_directories(is_wine: bool) -> (PathBuf, PathBuf, String) {
    let env_str = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    if is_wine {
        let user = env_str("USER")
            .or_else(|| env_str("LOGNAME"))
            .or_else(|| env_str("USERNAME"))
            .unwrap_or_else(|| "user".into());
        let wine_home = format!("Z:\\home\\{user}");
        let home = PathBuf::from(format!("/home/{user}"));
        let videos = home.join("Videos");
        return (home, videos, wine_home);
    }
    #[cfg(windows)]
    {
        let home = env_str("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\Users\\Default"));
        let videos = windows_videos_dir().unwrap_or_else(|| home.join("Videos"));
        (home, videos, String::new())
    }
    #[cfg(not(windows))]
    {
        let home = env_str("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        let videos = home.join("Videos");
        (home, videos, String::new())
    }
}

#[cfg(windows)]
fn windows_videos_dir() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    #[link(name = "shell32")]
    extern "system" {
        fn SHGetFolderPathW(
            hwnd: *mut c_void,
            csidl: std::os::raw::c_int,
            token: *mut c_void,
            flags: u32,
            path: *mut u16,
        ) -> i32;
    }
    const CSIDL_MYVIDEO: std::os::raw::c_int = 14;
    const CSIDL_FLAG_CREATE: i32 = 0x8000;
    const SHGFP_TYPE_CURRENT: u32 = 0;
    let mut buffer = [0u16; 260];
    let result = unsafe {
        SHGetFolderPathW(
            std::ptr::null_mut(),
            CSIDL_MYVIDEO | CSIDL_FLAG_CREATE,
            std::ptr::null_mut(),
            SHGFP_TYPE_CURRENT,
            buffer.as_mut_ptr(),
        )
    };
    if result >= 0 {
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(0);
        if len > 0 {
            return Some(PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len])));
        }
    }
    None
}

fn path_from_host_text(_prefix: &str, path: &Path) -> PathBuf {
    path.to_path_buf()
}

fn expand_home(text: &str, home: &Path) -> String {
    if text == "~" {
        return home.to_string_lossy().into_owned();
    }
    if let Some(rest) = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")) {
        return home.join(rest).to_string_lossy().into_owned();
    }
    text.to_owned()
}

fn trim_ascii(text: &str) -> &str {
    text.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\r' | '\n'))
}

fn join_wine(a: &str, b: &str) -> String {
    if a.is_empty() {
        return b.to_owned();
    }
    if b.is_empty() {
        return a.to_owned();
    }
    let mut out = a.to_owned();
    let last = out.as_bytes()[out.len() - 1];
    if last != b'\\' && last != b'/' {
        out.push('\\');
    }
    let b = if b.starts_with('\\') || b.starts_with('/') {
        &b[1..]
    } else {
        b
    };
    out.push_str(b);
    out
}

fn is_windows_absolute(text: &str) -> bool {
    let bytes = text.as_bytes();
    (bytes.len() >= 2 && bytes[1] == b':') || text.starts_with("\\\\")
}

fn is_wine_z_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 3 && matches!(bytes[0], b'Z' | b'z') && bytes[1] == b':' && bytes[2] == b'\\'
}

fn trim_trailing_separators(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    let mut bytes = text.as_bytes();
    while bytes.len() > 3 && matches!(bytes[bytes.len() - 1], b'\\' | b'/') {
        bytes = &bytes[..bytes.len() - 1];
    }
    if bytes.len() == text.len() {
        return path;
    }
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

pub fn ensure_dir(path: &Path) -> bool {
    if path.as_os_str().is_empty() {
        return false;
    }
    if path.is_dir() {
        return true;
    }
    fs::create_dir_all(path).is_ok() && path.is_dir()
}

pub fn file_exists(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
}

pub fn is_dir(path: &Path) -> bool {
    path.is_dir()
}

pub fn file_size(path: &Path) -> u64 {
    fs::metadata(path)
        .ok()
        .filter(|metadata| metadata.is_file())
        .map_or(0, |metadata| metadata.len())
}

pub fn file_mtime_epoch(path: &Path) -> f64 {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |duration| duration.as_secs_f64())
}

pub fn delete_file_quiet(path: &Path) {
    if !path.as_os_str().is_empty() {
        let _ = fs::remove_file(path);
    }
}

pub fn move_file_replace(src: &Path, dst: &Path) -> io::Result<()> {
    if let Some(parent) = dst.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(first) => {
            // Windows/Wine can refuse replacing an existing target on some
            // filesystems; remove then retry once.
            if dst.exists() {
                let _ = fs::remove_file(dst);
                if fs::rename(src, dst).is_ok() {
                    return Ok(());
                }
            }
            Err(first)
        }
    }
}

pub fn write_text_atomic(path: &Path, text: &str) -> io::Result<()> {
    write_bytes_atomic(path, text.as_bytes())
}

pub fn copy_file_atomic(src: &Path, dst: &Path) -> io::Result<()> {
    if let Some(parent) = dst.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let temp = crate::history::temp_path(dst, "part");
    fs::copy(src, &temp)?;
    if let Err(error) = fs::rename(&temp, dst) {
        // Windows/Wine reject replacing an existing destination with rename.
        if dst.exists() && fs::remove_file(dst).is_err() {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        if let Err(retry) = fs::rename(&temp, dst) {
            let _ = fs::remove_file(&temp);
            return Err(if dst.exists() { retry } else { error });
        }
    }
    Ok(())
}

/// List regular files in `dir` matching a simple glob (`*` and `?`).
pub fn list_files(dir: &Path, pattern: &str) -> Vec<String> {
    let mut result = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return result;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if wildcard_match(pattern, &name) {
            result.push(name);
        }
    }
    result.sort();
    result
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0usize, 0usize);
    let (mut star, mut matched) = (None, 0usize);
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            p += 1;
            matched = t;
        } else if let Some(star_pos) = star {
            p = star_pos + 1;
            matched += 1;
            t = matched;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

/// Delete interrupted export temp files in output root and one subdir level.
pub fn cleanup_stale_parts(output_dir: &Path) {
    if !output_dir.is_dir() {
        return;
    }
    let clean_dir = |dir: &Path| {
        for name in list_files(dir, ".*.part.*") {
            delete_file_quiet(&join_path(dir, &name));
        }
    };
    clean_dir(output_dir);
    let Ok(entries) = fs::read_dir(output_dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            clean_dir(&entry.path());
        }
    }
}

pub fn sanitize_stem(stem: &str) -> String {
    let transformed: Vec<u8> = stem
        .bytes()
        .map(|byte| {
            let invalid = byte < 0x20
                || matches!(
                    byte,
                    b'/' | b'\\' | b':' | b'*' | b'?' | b'"' | b'<' | b'>' | b'|'
                );
            if invalid {
                b'_'
            } else {
                byte
            }
        })
        .collect();
    let mut out = String::from_utf8_lossy(&transformed).into_owned();
    while out.starts_with(' ') || out.starts_with('.') {
        out.remove(0);
    }
    while out.ends_with(' ') || out.ends_with('.') {
        out.pop();
    }
    while out.len() > 160 {
        out.pop();
    }
    while out.ends_with(' ') || out.ends_with('.') {
        out.pop();
    }
    if out.is_empty() {
        out.push_str("UNI2_recording");
    }
    out
}

pub fn sanitize_job_key(job_id: &str) -> String {
    let mut key = String::with_capacity(job_id.len());
    for byte in job_id.bytes() {
        let allowed = byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-');
        key.push(if allowed { byte as char } else { '_' });
    }
    if key.is_empty() {
        key.push_str("job");
    }
    key
}

/// Base name using both Windows and Unix separators (matches the legacy BaseName helper).
pub fn base_name(path: &Path) -> String {
    base_name_text(&path.to_string_lossy())
}

pub fn base_name_text(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
}

/// Directory portion using both separators and preserving drive roots (matches DirName).
pub fn dir_name(path: &Path) -> PathBuf {
    dir_name_text(&path.to_string_lossy()).map_or_else(PathBuf::new, PathBuf::from)
}

pub fn dir_name_text(path: &str) -> Option<String> {
    let index = path.rfind(['/', '\\'])?;
    if index == 2 && path.len() > 2 && path.as_bytes()[1] == b':' {
        return Some(path[..3].to_owned());
    }
    Some(path[..index].to_owned())
}

/// Join a path using the separator style already present in the parent.
pub fn join_path(parent: &Path, child: &str) -> PathBuf {
    let base = parent.to_string_lossy();
    if base.is_empty() {
        return PathBuf::from(child);
    }
    if child.is_empty() {
        return parent.to_path_buf();
    }
    let sep = if (!base.contains('/') && base.contains('\\')) || cfg!(windows) {
        '\\'
    } else {
        '/'
    };
    let mut out = base.into_owned();
    if !out.ends_with('/') && !out.ends_with('\\') {
        out.push(sep);
    }
    match child.strip_prefix(['/', '\\']) {
        Some(rest) => {
            out.push_str(rest);
        }
        None => out.push_str(child),
    }
    PathBuf::from(out)
}

pub fn stem_name(name: &str) -> &str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rfind('.') {
        Some(index) if index > 0 => &base[..index],
        _ => base,
    }
}

pub fn unique_dir_path(parent: &Path, stem: &str) -> PathBuf {
    let clean = sanitize_stem(stem);
    for index in 1..=999 {
        let name = if index == 1 {
            clean.clone()
        } else {
            format!("{clean}_{index}")
        };
        let path = join_path(parent, &name);
        if !is_dir(&path) && !file_exists(&path) {
            return path;
        }
    }
    let fallback = format!(
        "{clean}_{}",
        local_time_stamp(unix_epoch_seconds_i64(), "%Y%m%d-%H%M%S")
    );
    join_path(parent, &fallback)
}

pub fn unique_file_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = join_path(dir, file_name);
    if !file_exists(&candidate) {
        return candidate;
    }
    let base = base_name_text(file_name);
    let stem = stem_name(&base);
    let ext = &base[stem.len()..];
    for index in 2..=999 {
        let candidate = join_path(dir, &format!("{stem}_{index}{ext}"));
        if !file_exists(&candidate) {
            return candidate;
        }
    }
    join_path(
        dir,
        &format!(
            "{stem}_{}{ext}",
            local_time_stamp(unix_epoch_seconds_i64(), "%H%M%S")
        ),
    )
}

pub fn unique_output_base(out_dir: &Path, stem: &str, format: &str) -> String {
    for index in 1..10000 {
        let candidate = if index == 1 {
            stem.to_owned()
        } else {
            format!("{stem}_{index}")
        };
        let video = join_path(out_dir, &format!("{candidate}.{format}"));
        let rep = join_path(out_dir, &format!("{candidate}.rep"));
        if !file_exists(&video) && !file_exists(&rep) {
            return candidate;
        }
    }
    format!("{stem}_{}", unix_epoch_ms())
}

/// Extracts the MR job id from `<name>_MR-YYYYMMDD-HHMMSS[-N].rep`.
pub fn extract_mr_job_id(file_name: &str) -> Option<String> {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let stem = base.strip_suffix(".rep")?;
    let pos = stem.rfind("_MR-")?;
    let start = pos + 4;
    let end = stem.len();
    if end.saturating_sub(start) < 15 {
        return None;
    }
    let bytes = stem.as_bytes();
    for (index, byte) in bytes[start..start + 15].iter().enumerate() {
        if index == 8 {
            if *byte != b'-' {
                return None;
            }
        } else if !byte.is_ascii_digit() {
            return None;
        }
    }
    let mut p = start + 15;
    if p < end {
        if bytes[p] != b'-' {
            return None;
        }
        p += 1;
        if p >= end {
            return None;
        }
        if !bytes[p..end].iter().all(u8::is_ascii_digit) {
            return None;
        }
    }
    Some(stem[start..end].to_owned())
}

pub fn replay_stem(rep_name: &str) -> String {
    stem_name(rep_name).to_owned()
}

pub fn replace_raw_suffix(name: &str) -> String {
    match name.rfind("_raw.mkv") {
        Some(pos) => format!("{}_failed_raw.mkv", &name[..pos]),
        None => name.to_owned(),
    }
}

pub fn unix_epoch_seconds_i64() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub fn unix_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

pub fn now_unix_double() -> f64 {
    unix_epoch_ms() as f64 / 1000.0
}

/// Monotonic seconds with an arbitrary origin (matches NowSteadySeconds usage).
pub fn now_steady_seconds() -> f64 {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

pub fn local_time_stamp(unix_seconds: i64, format: &str) -> String {
    static TIME_LOCK: Mutex<()> = Mutex::new(());
    extern "C" {
        fn localtime(timep: *const i64) -> *mut c_void;
        fn strftime(s: *mut c_char, max: usize, format: *const c_char, tm: *const c_void) -> usize;
    }
    let Ok(c_format) = CString::new(format) else {
        return String::new();
    };
    let _guard = TIME_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let time = unix_seconds;
    let mut buffer = [0u8; 128];
    let written = unsafe {
        let tm = localtime(&time);
        if tm.is_null() {
            return String::new();
        }
        strftime(
            buffer.as_mut_ptr().cast::<c_char>(),
            buffer.len(),
            c_format.as_ptr(),
            tm,
        )
    };
    if written == 0 {
        return String::new();
    }
    String::from_utf8_lossy(&buffer[..written]).into_owned()
}

/// Return the platform error code from the last failed filesystem operation.
pub fn os_error_code(error: &io::Error) -> u64 {
    error.raw_os_error().map_or(1, |code| code.max(0) as u64)
}

/// Ensure a directory exists, preserving the OS error code on failure.
pub fn ensure_dir_result(path: &Path) -> Result<(), u64> {
    if path.as_os_str().is_empty() {
        return Err(1);
    }
    if path.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(path).map_err(|error| os_error_code(&error))?;
    if path.is_dir() {
        Ok(())
    } else {
        Err(1)
    }
}

/// Read a regular file up to `max_bytes` (matches ReadTextFile).
pub fn read_text_file(path: &Path, max_bytes: u64) -> Option<Vec<u8>> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > max_bytes {
        return None;
    }
    fs::read(path).ok()
}

/// Modification stamp used for state.json change detection (size + mtime nanos).
pub fn file_stamp(path: &Path) -> Option<(u64, i64)> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let modified = metadata.modified().ok()?;
    let nanos = modified
        .duration_since(UNIX_EPOCH)
        .ok()
        .map_or(0, |duration| duration.as_nanos() as i64);
    Some((metadata.len(), nanos))
}

/// Return the OS error code of the last failed `copy_file_atomic` operation as
/// closely as possible (used for legacy localized error strings).
pub fn copy_file_atomic_code(src: &Path, dst: &Path) -> Result<(), u64> {
    copy_file_atomic(src, dst).map_err(|error| os_error_code(&error))
}

/// Open a folder in the OS file manager after ensuring it exists.
pub fn shell_open_folder(path: &Path) -> bool {
    if !ensure_dir(path) {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: *mut c_void,
                operation: *const u16,
                file: *const u16,
                parameters: *const u16,
                directory: *const u16,
                show: i32,
            ) -> *mut c_void;
        }
        let operation: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
        let file: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                operation.as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        (result as isize) > 32
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .is_ok()
    }
}

pub fn current_thread_id() -> u32 {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentThreadId() -> u32;
        }
        unsafe { GetCurrentThreadId() }
    }
    #[cfg(not(windows))]
    {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        thread_local! {
            static ID: u32 = NEXT.fetch_add(1, Ordering::Relaxed);
        }
        ID.with(|id| *id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "match-recorder-platform-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn extract_mr_job_id_matches_legacy_tag_format() {
        assert_eq!(
            extract_mr_job_id("dummy_MR-20261228-020000.rep").as_deref(),
            Some("20261228-020000")
        );
        assert_eq!(
            extract_mr_job_id("dummy_MR-20261228-020000-2.rep").as_deref(),
            Some("20261228-020000-2")
        );
        assert_eq!(extract_mr_job_id("dummy_MR-20261228.rep"), None);
        assert_eq!(extract_mr_job_id("plain.rep"), None);
    }

    #[test]
    fn sanitize_stem_matches_legacy_rules_and_preserves_utf8() {
        assert_eq!(sanitize_stem("  ../a:b?c* "), "_a_b_c_");
        assert_eq!(sanitize_stem("..."), "UNI2_recording");
        assert_eq!(sanitize_stem("série"), "série");
        assert_eq!(sanitize_job_key("test-2026/a"), "test-2026_a");
    }

    #[test]
    fn wildcard_and_part_cleanup_only_removes_stale_temp_files() {
        let dir = temp_dir("parts");
        fs::write(dir.join(".video.1.2.part.mp4"), b"x").unwrap();
        fs::write(dir.join("keep.mp4"), b"x").unwrap();
        let sub = dir.join("session");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join(".other.1.2.part.mkv"), b"x").unwrap();
        fs::write(sub.join("keep.rep"), b"x").unwrap();
        cleanup_stale_parts(&dir);
        assert!(!dir.join(".video.1.2.part.mp4").exists());
        assert!(!sub.join(".other.1.2.part.mkv").exists());
        assert!(dir.join("keep.mp4").exists());
        assert!(sub.join("keep.rep").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn unique_names_skip_existing_files_and_directories() {
        let dir = temp_dir("unique");
        fs::create_dir_all(dir.join("series")).unwrap();
        fs::write(dir.join("series_2"), b"").unwrap();
        assert_eq!(unique_dir_path(&dir, "series"), dir.join("series_3"));
        fs::write(dir.join("clip.mp4"), b"").unwrap();
        assert_eq!(unique_file_path(&dir, "clip.mp4"), dir.join("clip_2.mp4"));
        assert_eq!(unique_output_base(&dir, "clip", "mp4"), "clip_2");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn output_resolution_handles_home_expansion_and_relative_paths() {
        let dir = temp_dir("resolve");
        let addon = dir.join("Addons").join("MatchRecorder");
        let env = PlatformEnv::with_dirs(
            addon.clone(),
            dir.join("Replays"),
            false,
            String::new(),
            dir.join("home"),
            dir.join("home").join("Videos"),
        );
        assert_eq!(
            env.resolve_output_dir(""),
            dir.join("home").join("Videos").join("UNI2-Recordings")
        );
        assert_eq!(
            env.resolve_output_dir("~/clips"),
            dir.join("home").join("clips")
        );
        assert_eq!(
            env.resolve_output_dir("clips"),
            dir.join("home").join("clips")
        );
        assert_eq!(
            env.resolve_output_dir("/tmp/out"),
            PathBuf::from("/tmp/out")
        );
        assert_eq!(env.state_path(), addon.join("ipc").join("state.json"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn wine_paths_map_unix_paths_to_z_drive_and_back_for_display() {
        let env = PlatformEnv::with_dirs(
            PathBuf::from("C:\\Addons\\MatchRecorder"),
            PathBuf::from("C:\\Replays"),
            true,
            "Z:\\home\\alice".into(),
            PathBuf::from("/home/alice"),
            PathBuf::from("/home/alice/Videos"),
        );
        assert_eq!(
            env.resolve_output_dir(""),
            PathBuf::from("Z:\\home\\alice\\Videos\\UNI2-Recordings")
        );
        assert_eq!(
            env.resolve_output_dir("/tmp/clips"),
            PathBuf::from("Z:\\tmp\\clips")
        );
        assert_eq!(
            env.resolve_output_dir("~/clips"),
            PathBuf::from("Z:\\home\\alice\\clips")
        );
        assert_eq!(
            env.internal_path("/home/alice/Videos/UNI2-Recordings/a.mp4"),
            PathBuf::from("Z:\\home\\alice\\Videos\\UNI2-Recordings\\a.mp4")
        );
        assert_eq!(
            env.display_path(Path::new("Z:\\home\\alice\\Videos\\UNI2-Recordings\\a.mp4")),
            "/home/alice/Videos/UNI2-Recordings/a.mp4"
        );
    }

    #[test]
    fn replay_copy_is_atomic_and_replaces_existing_without_partial_files() {
        let dir = temp_dir("copy");
        let src = dir.join("src.rep");
        let dst = dir.join("dst.rep");
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        copy_file_atomic(&src, &dst).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new");
        assert!(list_files(&dir, "*.part*").is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn timestamp_formatting_produces_expected_shape() {
        let stamp = local_time_stamp(1_700_000_000, "%Y%m%d-%H%M%S");
        assert_eq!(stamp.len(), 15);
        assert_eq!(&stamp[8..9], "-");
        assert!(stamp.chars().filter(|c| *c == '-').count() == 1);
    }
}
