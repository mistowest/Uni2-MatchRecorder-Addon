//! Boundary between the controller and the media pipeline.
//!
//! Stage 2 owns all controller semantics and calls these operations; the real
//! Windows D3D9/WASAPI/FFmpeg implementation plugs in behind this trait without
//! changing IPC or history behavior. Tests use deterministic in-memory fakes.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

#[derive(Debug, Clone, PartialEq)]
pub struct CaptureConfig {
    pub job_id: String,
    pub kind: String,
    pub format: String,
    pub encode: String,
    pub crf: i32,
    pub fps: i32,
    pub quality: String,
    pub audio_bitrate: i32,
    pub raw_path: PathBuf,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            job_id: String::new(),
            kind: "match".into(),
            format: "mp4".into(),
            encode: "copy".into(),
            crf: 20,
            fps: 60,
            quality: "leve".into(),
            audio_bitrate: 192_000,
            raw_path: PathBuf::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CaptureResult {
    pub raw_exists: bool,
    pub audio_ok: bool,
    pub audio_only_game: bool,
    pub video_encoded: bool,
    pub audio_encoded: bool,
    pub raw_path: PathBuf,
    pub raw_size: u64,
    pub src_width: i32,
    pub src_height: i32,
    pub out_width: i32,
    pub out_height: i32,
    pub frames_captured: u32,
    pub frames_encoded: u32,
    pub frames_dropped: u32,
    pub audio_packets: u64,
    pub audio_desc: String,
    pub audio_error: String,
    pub error: String,
}

impl Default for CaptureResult {
    fn default() -> Self {
        Self {
            raw_exists: false,
            audio_ok: false,
            audio_only_game: true,
            video_encoded: false,
            audio_encoded: false,
            raw_path: PathBuf::new(),
            raw_size: 0,
            src_width: 0,
            src_height: 0,
            out_width: 0,
            out_height: 0,
            frames_captured: 0,
            frames_encoded: 0,
            frames_dropped: 0,
            audio_packets: 0,
            audio_desc: String::new(),
            audio_error: String::new(),
            error: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaInfo {
    pub valid: bool,
    pub has_video: bool,
    pub has_audio: bool,
    pub has_duration: bool,
    pub duration: f64,
    pub width: i32,
    pub height: i32,
}

pub trait CaptureSession: Send {
    /// Stop capture and finalize the raw file. Consumes the active session.
    fn stop(&mut self) -> CaptureResult;
    fn fatal_failed(&self) -> bool;
    fn fatal_message(&self) -> String;
}

/// Thread-safe media backend shared between controller and finalize worker.
pub trait MediaBackend: Send + Sync {
    fn start_capture(&self, config: &CaptureConfig) -> Result<Box<dyn CaptureSession>, String>;
    fn probe_media(&self, path: &Path) -> MediaInfo;
    fn remux_media(
        &self,
        src: &Path,
        dst: &Path,
        format: &str,
        encode: &str,
        crf: i32,
        cancel: &AtomicBool,
    ) -> Result<(), String>;
    /// Release any process-wide media resources on host shutdown.
    fn shutdown(&self) {}
}

/// Backend used while no platform capture engine is compiled in (e.g. host
/// unit tests or non-Windows CI builds). It never fabricates media.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnavailableMediaBackend;

impl MediaBackend for UnavailableMediaBackend {
    fn start_capture(&self, _config: &CaptureConfig) -> Result<Box<dyn CaptureSession>, String> {
        Err(crate::i18n::translate("rec.no_frames").to_owned())
    }

    fn probe_media(&self, _path: &Path) -> MediaInfo {
        MediaInfo::default()
    }

    fn remux_media(
        &self,
        _src: &Path,
        _dst: &Path,
        _format: &str,
        _encode: &str,
        _crf: i32,
        _cancel: &AtomicBool,
    ) -> Result<(), String> {
        Err(crate::i18n::translate("remux.no_video_track").to_owned())
    }
}
