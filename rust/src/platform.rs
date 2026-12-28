//! Filesystem and path helpers compatible with the legacy native controller.
//!
//! Paths are kept as normal [`PathBuf`] values. The controller stores display
//! paths in job entries and converts them back to internal paths when opening
//! files, matching the C++ InternalPath/DisplayPath pair under Wine.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::raw::{c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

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
        let ipc_dir = addon_dir.join("ipc");
        let work_dir = addon_dir.join("work");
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
        self.ipc_dir.join("state.json")
    }

    pub fn host_path(&self) -> PathBuf {
        self.ipc_dir.join("host.json")
    }

    pub fn history_path(&self) -> PathBuf {
        self.work_dir.join("history.json")
    }

    pub fn log_path(&self) -> PathBuf {
        self.work_dir.join("native.log")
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
        let path = PathBuf::from(expanded);
        if path.is_absolute() {
            path
        } else {
            self.home_dir.join(path)
        }
    }

    /// Resolve the configured output directory with the same defaults,
    /// expansion and Wine drive mapping as ResolveOutputDir in util.cpp.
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
    bytes.len() >= 3
        && matches!(bytes[0], b'Z' | b'z')
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

fn trim_trailing_separators(mut path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if text.len() <= 3 {
        return path;
    }
    let trimmed = text.trim_end_matches(['\\', '/']);
    if trimmed.is_empty() {
        return path;
    }
    path = PathBuf::from(trimmed);
    path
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
        let _ = fs::remove_file(&temp);
        // Retry replacing an existing destination.
        let _ = fs::remove_file(dst);
        fs::rename(&temp, dst).map_err(|_| error)?;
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
            delete_file_quiet(&dir.join(name));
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
    if out.len() > 160 {
        out.truncate(160);
        while out
            .as_bytes()
            .last()
            .is_some_and(|byte| byte & 0xC0 == 0x80)
        {
            out.pop();
        }
        while out.ends_with(' ') || out.ends_with('.') {
            out.pop();
        }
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

fn stem_name(name: &str) -> &str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rfind('.') {
        Some(index) if index > 0 => &base[..index],
        _ => base,
    }
}

pub fn base_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn dir_name(path: &Path) -> PathBuf {
    path.parent().map(Path::to_path_buf).unwrap_or_default()
}

pub fn unique_dir_path(parent: &Path, stem: &str) -> PathBuf {
    let clean = sanitize_stem(stem);
    for index in 1..=999 {
        let name = if index == 1 {
            clean.clone()
        } else {
            format!("{clean}_{index}")
        };
        let path = parent.join(&name);
        if !path.exists() {
            return path;
        }
    }
    let fallback = format!(
        "{clean}_{}",
        local_time_stamp(unix_epoch_seconds_i64(), "%Y%m%d-%H%M%S")
    );
    parent.join(fallback)
}

pub fn unique_file_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !file_exists(&candidate) {
        return candidate;
    }
    let stem = stem_name(file_name);
    let ext = &file_name[stem.len()..];
    for index in 2..=999 {
        let candidate = dir.join(format!("{stem}_{index}{ext}"));
        if !file_exists(&candidate) {
            return candidate;
        }
    }
    dir.join(format!(
        "{stem}_{}{ext}",
        local_time_stamp(unix_epoch_seconds_i64(), "%H%M%S")
    ))
}

pub fn unique_output_base(out_dir: &Path, stem: &str, format: &str) -> String {
    for index in 1..10000 {
        let candidate = if index == 1 {
            stem.to_owned()
        } else {
            format!("{stem}_{index}")
        };
        let video = out_dir.join(format!("{candidate}.{format}"));
        let rep = out_dir.join(format!("{candidate}.rep"));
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
    let base = base_name(Path::new(rep_name));
    stem_name(&base).to_owned()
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
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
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
