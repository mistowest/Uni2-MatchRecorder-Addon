//! Native media backend: D3D9 capture, WASAPI/Wine audio and FFmpeg muxing.
//!
//! On non-Windows builds or when the FFmpeg static libraries are not present
//! at build time, the backend falls back to `UnavailableMediaBackend`, which
//! never fabricates media files. Windows media code lives in submodules gated
//! with `#[cfg(all(windows, ffmpeg))]` so CI builds stay clean.

use std::sync::Arc;

#[cfg(not(all(windows, ffmpeg)))]
use match_recorder_core::UnavailableMediaBackend;
use match_recorder_core::{MediaBackend, PlatformEnv};

use crate::abi::Uni2AddonHost;

#[cfg(all(windows, ffmpeg))]
mod audio;
#[cfg(all(windows, ffmpeg))]
mod ffi;
#[cfg(all(windows, ffmpeg))]
mod hook;
#[cfg(all(windows, ffmpeg))]
mod recorder;
#[cfg(all(windows, ffmpeg))]
mod remux;
#[cfg(all(windows, ffmpeg))]
mod win;

#[cfg(all(windows, ffmpeg))]
use std::ffi::CString;

#[cfg(all(windows, ffmpeg))]
pub(super) fn cstring(text: &str) -> CString {
    match CString::new(text) {
        Ok(value) => value,
        Err(_) => {
            let filtered: Vec<u8> = text.bytes().filter(|byte| *byte != 0).collect();
            CString::new(filtered).unwrap_or_default()
        }
    }
}

#[cfg(all(windows, ffmpeg))]
pub(super) fn log_info(message: &str) {
    crate::logging::info(message);
}

#[cfg(all(windows, ffmpeg))]
pub(super) fn log_warn(message: &str) {
    crate::logging::warn(message);
}

#[cfg(all(windows, ffmpeg))]
pub(super) fn log_error(message: &str) {
    crate::logging::error(message);
}

pub fn create_backend(env: &PlatformEnv) -> Arc<dyn MediaBackend> {
    #[cfg(all(windows, ffmpeg))]
    {
        return Arc::new(recorder::WindowsMediaBackend::new(env.is_wine));
    }
    #[cfg(not(all(windows, ffmpeg)))]
    {
        let _ = env;
        Arc::new(UnavailableMediaBackend)
    }
}

pub fn register_host_callbacks(host: &Uni2AddonHost) {
    #[cfg(all(windows, ffmpeg))]
    hook::register_host_callbacks(host);
    #[cfg(not(all(windows, ffmpeg)))]
    let _ = host;
}

/// Called before the controller is stopped (legacy shutdown order: disable
/// the Present hook first, then stop the controller, then release audio).
pub fn before_shutdown() {
    #[cfg(all(windows, ffmpeg))]
    hook::before_shutdown();
}

/// Called after the controller loop has stopped.
pub fn shutdown() {
    #[cfg(all(windows, ffmpeg))]
    {
        audio::instance().shutdown();
        hook::shutdown();
    }
}
