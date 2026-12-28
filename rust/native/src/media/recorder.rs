//! D3D9 readback capture, libx264/AAC encoding and raw MKV pipeline.
//!
//! Mirrors native/src/recorder.cpp. The render/Present thread copies the
//! backbuffer into staged SYSTEMMEM surfaces; the encode thread locks those
//! surfaces, converts BGRA to YUV420P and muxes the raw Matroska stream.

use std::collections::VecDeque;
use std::ffi::{c_int, c_void};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use match_recorder_core::i18n::{format as trf_raw, translate as tr, TextArg};
use match_recorder_core::media::{
    CaptureConfig, CaptureResult, CaptureSession, MediaBackend, MediaInfo,
};
use match_recorder_core::platform::{delete_file_quiet, dir_name, ensure_dir, file_size};

use crate::host_ptr;

use super::audio::{self, AudioFormat, AudioSink};
use super::ffi::*;
use super::remux;
use super::win;
use super::{cstring, log_error, log_info, log_warn};

const STAGING_POOL_SIZE: usize = 4;
const AUDIO_LEAD_US: i64 = 20_000;
const AUDIO_GAP_THRESHOLD_US: f64 = 150_000.0;
const MAX_AUDIO_QUEUE_CHUNKS: usize = 1500;
const MAX_SILENCE_SAMPLES: i32 = 48_000 * 8;
const AUDIO_BATCH_PER_LOOP: usize = 8;
const OUT_CAP_HEIGHT: i32 = 720;

fn trf(key: &str, detail: &str) -> String {
    trf_raw(key, &[TextArg::Str(detail)])
}

fn lock_mutex<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

struct QualityProfile {
    x264_preset: &'static str,
    sws_flags: c_int,
    crf: i32,
    cap720: bool,
}

fn profile_for(quality: &str) -> QualityProfile {
    if quality == "alto" {
        QualityProfile {
            x264_preset: "veryfast",
            sws_flags: SWS_BILINEAR,
            crf: 18,
            cap720: false,
        }
    } else if quality == "equilibrado" {
        QualityProfile {
            x264_preset: "veryfast",
            sws_flags: SWS_BILINEAR,
            crf: 19,
            cap720: true,
        }
    } else {
        QualityProfile {
            x264_preset: "superfast",
            sws_flags: SWS_FAST_BILINEAR,
            crf: 20,
            cap720: true,
        }
    }
}

fn compute_output_size(src_w: i32, src_h: i32, cap720: bool) -> (i32, i32) {
    let (mut out_w, mut out_h) = if cap720 && src_h > OUT_CAP_HEIGHT {
        let height = OUT_CAP_HEIGHT;
        let width =
            ((src_w as i64 * OUT_CAP_HEIGHT as i64 + (src_h / 2) as i64) / src_h as i64) as i32;
        (width, height)
    } else {
        (src_w, src_h)
    };
    out_w &= !1;
    out_h &= !1;
    if out_w < 2 {
        out_w = 2;
    }
    if out_h < 2 {
        out_h = 2;
    }
    (out_w, out_h)
}

fn input_sample_format(format: &AudioFormat) -> (c_int, u16) {
    let Some(wavier) = format.wfx() else {
        return (AV_SAMPLE_FMT_NONE, 0);
    };
    let mut tag = wavier.w_format_tag;
    if tag == win::WAVE_FORMAT_EXTENSIBLE && format.raw.len() >= 40 {
        let sub = u16::from_le_bytes([format.raw[24], format.raw[25]]);
        if sub != 0 {
            tag = sub;
        }
    }
    let sample_fmt = if tag == 3 {
        if wavier.w_bits_per_sample == 32 {
            AV_SAMPLE_FMT_FLT
        } else if wavier.w_bits_per_sample == 64 {
            AV_SAMPLE_FMT_DBL
        } else {
            AV_SAMPLE_FMT_NONE
        }
    } else if tag == 1 {
        if wavier.w_bits_per_sample == 16 {
            AV_SAMPLE_FMT_S16
        } else if wavier.w_bits_per_sample == 32 {
            AV_SAMPLE_FMT_S32
        } else if wavier.w_bits_per_sample == 8 {
            AV_SAMPLE_FMT_U8
        } else {
            AV_SAMPLE_FMT_NONE
        }
    } else {
        AV_SAMPLE_FMT_NONE
    };
    (sample_fmt, tag)
}

fn av_err_string(ret: c_int) -> String {
    av_err(ret)
}

#[repr(C)]
struct D3dSurfaceDesc {
    format: u32,
    _pad: [u8; 20],
    width: u32,
    height: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D3dLockedRect {
    pitch: i32,
    bits: *mut c_void,
}

unsafe impl Send for StagingEntry {}
unsafe impl Sync for StagingEntry {}

struct StagingEntry {
    surface: *mut c_void,
    width: u32,
    height: u32,
    format: u32,
}

impl StagingEntry {
    fn new(surface: *mut c_void, width: u32, height: u32, format: u32) -> Self {
        Self {
            surface,
            width,
            height,
            format,
        }
    }
}

impl Drop for StagingEntry {
    fn drop(&mut self) {
        if !self.surface.is_null() {
            unsafe {
                win::com_release(self.surface);
            }
            self.surface = ptr::null_mut();
        }
    }
}

struct MediaPipeline {
    fmt: *mut AvFormatContext,
    vs: *mut AvStream,
    as_: *mut AvStream,
    vc: *mut AvCodecContext,
    ac: *mut AvCodecContext,
    vf: *mut AvFrame,
    af: *mut AvFrame,
    pkt: *mut AvPacket,
    sws: *mut SwsContext,
    swr: *mut SwrContext,
    src_w: i32,
    src_h: i32,
    out_w: i32,
    out_h: i32,
    in_rate: i32,
    in_channels: i32,
    in_block: i32,
    in_fmt: c_int,
    audio_enabled: bool,
    header_written: bool,
}

impl MediaPipeline {
    fn new() -> Self {
        Self {
            fmt: ptr::null_mut(),
            vs: ptr::null_mut(),
            as_: ptr::null_mut(),
            vc: ptr::null_mut(),
            ac: ptr::null_mut(),
            vf: ptr::null_mut(),
            af: ptr::null_mut(),
            pkt: ptr::null_mut(),
            sws: ptr::null_mut(),
            swr: ptr::null_mut(),
            src_w: 0,
            src_h: 0,
            out_w: 0,
            out_h: 0,
            in_rate: 0,
            in_channels: 0,
            in_block: 0,
            in_fmt: AV_SAMPLE_FMT_NONE,
            audio_enabled: false,
            header_written: false,
        }
    }
}

unsafe impl Send for MediaPipeline {}

impl Drop for MediaPipeline {
    fn drop(&mut self) {
        unsafe {
            if !self.sws.is_null() {
                sws_freeContext(self.sws);
                self.sws = ptr::null_mut();
            }
            if !self.swr.is_null() {
                swr_free(&mut self.swr);
            }
            if !self.vf.is_null() {
                av_frame_free(&mut self.vf);
            }
            if !self.af.is_null() {
                av_frame_free(&mut self.af);
            }
            if !self.pkt.is_null() {
                av_packet_free(&mut self.pkt);
            }
            if !self.vc.is_null() {
                avcodec_free_context(&mut self.vc);
            }
            if !self.ac.is_null() {
                avcodec_free_context(&mut self.ac);
            }
            if !self.fmt.is_null() {
                if !(*self.fmt).pb.is_null() {
                    avio_closep(ptr::addr_of_mut!((*self.fmt).pb));
                }
                avformat_free_context(self.fmt);
                self.fmt = ptr::null_mut();
            }
        }
    }
}

struct QueueState {
    video: VecDeque<QueuedFrame>,
    audio: VecDeque<AudioChunk>,
    audio_free: Vec<Vec<u8>>,
    stopping: bool,
}

struct QueuedFrame {
    staging: Arc<StagingEntry>,
    width: i32,
    height: i32,
    pts_us: i64,
}

struct AudioChunk {
    bytes: Vec<u8>,
    qpc: i64,
}

struct CaptureMeta {
    audio_format: AudioFormat,
    audio_desc: String,
    audio_only_game: bool,
    audio_ok: bool,
    audio_error: String,
}

impl CaptureMeta {
    fn new() -> Self {
        Self {
            audio_format: AudioFormat::default(),
            audio_desc: String::new(),
            audio_only_game: true,
            audio_ok: false,
            audio_error: String::new(),
        }
    }
}

struct EncoderState {
    pipeline: Option<MediaPipeline>,
    input_carry: Vec<u8>,
    combined: Vec<u8>,
    tmp_left: Vec<f32>,
    tmp_right: Vec<f32>,
    conv_left: Vec<f32>,
    conv_right: Vec<f32>,
    conv_head: usize,
    audio_emitted_samples: i64,
    audio_started: bool,
    audio_expected_end_qpc: i64,
    audio_packets_written: u64,
    frames_encoded: u32,
    last_video_pts_us: i64,
    meta: CaptureMeta,
    write_error: String,
}

impl EncoderState {
    fn new() -> Self {
        Self {
            pipeline: None,
            input_carry: Vec::new(),
            combined: Vec::new(),
            tmp_left: Vec::new(),
            tmp_right: Vec::new(),
            conv_left: Vec::new(),
            conv_right: Vec::new(),
            conv_head: 0,
            audio_emitted_samples: 0,
            audio_started: false,
            audio_expected_end_qpc: 0,
            audio_packets_written: 0,
            frames_encoded: 0,
            last_video_pts_us: -1,
            meta: CaptureMeta::new(),
            write_error: String::new(),
        }
    }
}

struct DeviceState {
    staging: Vec<Arc<StagingEntry>>,
    staging_graveyard: Vec<Arc<StagingEntry>>,
    staging_width: u32,
    staging_height: u32,
    staging_format: u32,
    scaled_rt: *mut c_void,
    scaled_width: u32,
    scaled_height: u32,
    scaled_format: u32,
    fallback_rt: *mut c_void,
    fallback_width: u32,
    fallback_height: u32,
    fallback_format: u32,
    scale_path_failed: bool,
    readback_fail_logged: bool,
    last_readback_fail_log: f64,
    next_capture_qpc: i64,
    first_frame_qpc: i64,
}

unsafe impl Send for DeviceState {}

impl DeviceState {
    fn new() -> Self {
        Self {
            staging: Vec::new(),
            staging_graveyard: Vec::new(),
            staging_width: 0,
            staging_height: 0,
            staging_format: win::D3DFMT_UNKNOWN,
            scaled_rt: ptr::null_mut(),
            scaled_width: 0,
            scaled_height: 0,
            scaled_format: win::D3DFMT_UNKNOWN,
            fallback_rt: ptr::null_mut(),
            fallback_width: 0,
            fallback_height: 0,
            fallback_format: win::D3DFMT_UNKNOWN,
            scale_path_failed: false,
            readback_fail_logged: false,
            last_readback_fail_log: -100.0,
            next_capture_qpc: 0,
            first_frame_qpc: 0,
        }
    }

    fn reset_resources(&mut self) {
        self.staging.clear();
        self.staging_graveyard.clear();
        self.staging_width = 0;
        self.staging_height = 0;
        self.staging_format = win::D3DFMT_UNKNOWN;
        if !self.scaled_rt.is_null() {
            unsafe {
                win::com_release(self.scaled_rt);
            }
            self.scaled_rt = ptr::null_mut();
        }
        self.scaled_width = 0;
        self.scaled_height = 0;
        self.scaled_format = win::D3DFMT_UNKNOWN;
        if !self.fallback_rt.is_null() {
            unsafe {
                win::com_release(self.fallback_rt);
            }
            self.fallback_rt = ptr::null_mut();
        }
        self.fallback_width = 0;
        self.fallback_height = 0;
        self.fallback_format = win::D3DFMT_UNKNOWN;
        self.scale_path_failed = false;
    }

    fn release_targets(&mut self) {
        self.staging.clear();
        self.staging_graveyard.clear();
        self.staging_width = 0;
        self.staging_height = 0;
        self.staging_format = win::D3DFMT_UNKNOWN;
        if !self.scaled_rt.is_null() {
            unsafe {
                win::com_release(self.scaled_rt);
            }
            self.scaled_rt = ptr::null_mut();
        }
        self.scaled_width = 0;
        self.scaled_height = 0;
        self.scaled_format = win::D3DFMT_UNKNOWN;
        if !self.fallback_rt.is_null() {
            unsafe {
                win::com_release(self.fallback_rt);
            }
            self.fallback_rt = ptr::null_mut();
        }
        self.fallback_width = 0;
        self.fallback_height = 0;
        self.fallback_format = win::D3DFMT_UNKNOWN;
    }
}

pub(super) struct Recorder {
    cfg: CaptureConfig,
    fatal_failed: AtomicBool,
    fatal_message: Mutex<String>,
    accepting: AtomicBool,
    stopped: AtomicBool,
    in_render: AtomicI32,
    t0_qpc: AtomicI64,
    queue: Mutex<QueueState>,
    queue_cv: Condvar,
    encoder: Mutex<EncoderState>,
    encode_thread: Mutex<Option<JoinHandle<()>>>,
    device: Mutex<DeviceState>,
    frames_captured: AtomicU32,
    frames_dropped: AtomicU32,
    src_width: AtomicI32,
    src_height: AtomicI32,
    out_width: AtomicI32,
    out_height: AtomicI32,
    pipeline_present: AtomicBool,
}

static ACTIVE_RECORDER: Mutex<Option<Arc<Recorder>>> = Mutex::new(None);

struct InRenderGuard {
    recorder: Arc<Recorder>,
}

impl Drop for InRenderGuard {
    fn drop(&mut self) {
        self.recorder.in_render.fetch_sub(1, Ordering::SeqCst);
    }
}

fn with_active_recorder<F: FnOnce(&Recorder)>(action: F) {
    let recorder = {
        let guard = lock_mutex(&ACTIVE_RECORDER);
        match guard.as_ref() {
            Some(recorder) => {
                recorder.in_render.fetch_add(1, Ordering::SeqCst);
                Arc::clone(recorder)
            }
            None => return,
        }
    };
    let _in_render = InRenderGuard {
        recorder: Arc::clone(&recorder),
    };
    action(&recorder);
}

pub(super) fn present_capture(device: *mut c_void) {
    if device.is_null() {
        return;
    }
    with_active_recorder(|recorder| recorder.capture_frame(device));
}

pub(super) fn render_callback() {
    let host = host_ptr();
    if host.is_null() {
        return;
    }
    let host = unsafe { &*host };
    let Some(get_device) = host.get_d3d9_device else {
        return;
    };
    let device = unsafe { get_device() };
    if device.is_null() {
        return;
    }
    with_active_recorder(|recorder| recorder.capture_frame(device));
}

pub(super) fn device_lost_callback() {
    with_active_recorder(|recorder| {
        lock_mutex(&recorder.device).reset_resources();
    });
}

pub(super) fn device_reset_callback() {
    with_active_recorder(|recorder| {
        lock_mutex(&recorder.device).reset_resources();
    });
}

impl Recorder {
    fn new(cfg: CaptureConfig) -> Self {
        Self {
            cfg,
            fatal_failed: AtomicBool::new(false),
            fatal_message: Mutex::new(String::new()),
            accepting: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            in_render: AtomicI32::new(0),
            t0_qpc: AtomicI64::new(0),
            queue: Mutex::new(QueueState {
                video: VecDeque::new(),
                audio: VecDeque::new(),
                audio_free: Vec::new(),
                stopping: false,
            }),
            queue_cv: Condvar::new(),
            encoder: Mutex::new(EncoderState::new()),
            encode_thread: Mutex::new(None),
            device: Mutex::new(DeviceState::new()),
            frames_captured: AtomicU32::new(0),
            frames_dropped: AtomicU32::new(0),
            src_width: AtomicI32::new(0),
            src_height: AtomicI32::new(0),
            out_width: AtomicI32::new(0),
            out_height: AtomicI32::new(0),
            pipeline_present: AtomicBool::new(false),
        }
    }

    fn start(self: &Arc<Self>, is_wine: bool) -> Result<(), String> {
        delete_file_quiet(&self.cfg.raw_path);
        let _start_qpc = win::qpc_now();
        {
            let mut queue = lock_mutex(&self.queue);
            queue.video.clear();
            queue.audio.clear();
            queue.stopping = false;
        }
        self.fatal_failed.store(false, Ordering::SeqCst);
        lock_mutex(&self.fatal_message).clear();
        self.accepting.store(true, Ordering::SeqCst);

        {
            let mut enc = lock_mutex(&self.encoder);
            enc.meta = CaptureMeta::new();
            enc.write_error.clear();
        }

        let sink: Arc<dyn AudioSink> = Arc::clone(self) as Arc<dyn AudioSink>;
        let audio_result = audio::instance().start(sink, is_wine);
        match audio_result {
            Ok(started) => {
                let mut enc = lock_mutex(&self.encoder);
                enc.meta.audio_format = started.format;
                enc.meta.audio_desc = started.desc;
                enc.meta.audio_only_game = started.only_game;
                enc.meta.audio_ok = true;
                enc.meta.audio_error.clear();
            }
            Err(error) => {
                let message = if error.is_empty() {
                    tr("rec.audio_unavailable").to_owned()
                } else {
                    error
                };
                {
                    let mut enc = lock_mutex(&self.encoder);
                    enc.meta.audio_format = AudioFormat::default();
                    enc.meta.audio_desc.clear();
                    enc.meta.audio_only_game = true;
                    enc.meta.audio_ok = false;
                    enc.meta.audio_error = message.clone();
                }
                log_warn(&format!(
                    "audio: {message}; recording will continue without an audio track"
                ));
            }
        }

        let thread_recorder = Arc::clone(self);
        let spawned = thread::Builder::new()
            .name("match-recorder-encode".into())
            .spawn(move || thread_recorder.encode_loop());
        match spawned {
            Ok(handle) => {
                *lock_mutex(&self.encode_thread) = Some(handle);
            }
            Err(_) => {
                self.accepting.store(false, Ordering::SeqCst);
                audio::instance().stop();
                return Err(tr("rec.start_thread_failed").to_owned());
            }
        }

        {
            let mut active = lock_mutex(&ACTIVE_RECORDER);
            *active = Some(Arc::clone(self));
        }
        log_info(&format!(
            "capture started job={} raw={}",
            self.cfg.job_id,
            self.cfg.raw_path.to_string_lossy()
        ));
        Ok(())
    }

    fn stop(&self) -> CaptureResult {
        let mut result = CaptureResult::default();
        if self.stopped.swap(true, Ordering::SeqCst) {
            return result;
        }

        {
            let mut active = lock_mutex(&ACTIVE_RECORDER);
            let is_current = active
                .as_ref()
                .is_some_and(|recorder| std::ptr::eq(Arc::as_ptr(recorder), self as *const Self));
            if is_current {
                *active = None;
            }
        }
        while self.in_render.load(Ordering::SeqCst) > 0 {
            thread::sleep(std::time::Duration::from_millis(1));
        }

        self.accepting.store(false, Ordering::SeqCst);
        audio::instance().stop();
        {
            let mut queue = lock_mutex(&self.queue);
            queue.stopping = true;
        }
        self.queue_cv.notify_all();
        let handle = lock_mutex(&self.encode_thread).take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }

        lock_mutex(&self.device).release_targets();
        {
            let mut queue = lock_mutex(&self.queue);
            queue.video.clear();
            queue.audio.clear();
            queue.audio_free.clear();
        }

        let enc = lock_mutex(&self.encoder);
        let raw_size = file_size(&self.cfg.raw_path);
        result.raw_path = self.cfg.raw_path.clone();
        result.raw_size = raw_size;
        result.raw_exists = raw_size > 1000;
        result.src_width = self.src_width.load(Ordering::SeqCst);
        result.src_height = self.src_height.load(Ordering::SeqCst);
        result.out_width = self.out_width.load(Ordering::SeqCst);
        result.out_height = self.out_height.load(Ordering::SeqCst);
        result.frames_captured = self.frames_captured.load(Ordering::SeqCst);
        result.frames_encoded = enc.frames_encoded;
        result.frames_dropped = self.frames_dropped.load(Ordering::SeqCst);
        result.audio_packets = enc.audio_packets_written;
        result.audio_desc = enc.meta.audio_desc.clone();
        result.audio_only_game = enc.meta.audio_only_game;
        result.audio_ok = enc.meta.audio_ok && enc.audio_packets_written > 0;
        result.audio_encoded = enc.audio_packets_written > 0;
        result.video_encoded = enc.frames_encoded > 0;
        if self.fatal_failed.load(Ordering::SeqCst) {
            result.error = lock_mutex(&self.fatal_message).clone();
        } else if !enc.write_error.is_empty() {
            result.error = enc.write_error.clone();
        } else if enc.frames_encoded == 0 {
            result.error = tr("rec.no_frames").to_owned();
        }
        if !enc.meta.audio_ok && result.audio_ok {
            result.audio_ok = true;
        }
        if result.audio_error.is_empty() {
            result.audio_error = enc.meta.audio_error.clone();
        }
        if !result.audio_ok && result.audio_error.is_empty() && !enc.meta.audio_ok {
            result.audio_error = tr("rec.audio_unavailable").to_owned();
        }
        drop(enc);

        log_info(&format!(
            "capture stopped job={} raw={}B frames={} enc={} drop={} audioPkts={} err={}",
            self.cfg.job_id,
            result.raw_size,
            result.frames_captured,
            result.frames_encoded,
            result.frames_dropped,
            result.audio_packets,
            if result.error.is_empty() {
                "-"
            } else {
                result.error.as_str()
            }
        ));
        result
    }

    fn on_audio_data(&self, data: Option<&[u8]>, bytes: usize, qpc: i64) {
        if !self.accepting.load(Ordering::SeqCst) || bytes == 0 {
            return;
        }
        let mut queue = lock_mutex(&self.queue);
        if !self.accepting.load(Ordering::SeqCst) && queue.stopping {
            return;
        }
        let mut buffer = queue.audio_free.pop().unwrap_or_default();
        match data {
            Some(slice) => {
                buffer.clear();
                let take = bytes.min(slice.len());
                buffer.extend_from_slice(&slice[..take]);
                if take < bytes {
                    buffer.resize(bytes, 0);
                }
            }
            None => {
                buffer.clear();
                buffer.resize(bytes, 0);
            }
        }
        if queue.audio.len() >= MAX_AUDIO_QUEUE_CHUNKS {
            queue.audio.pop_front();
        }
        queue.audio.push_back(AudioChunk { bytes: buffer, qpc });
    }

    fn fail_pipeline(&self, message: String) {
        if self.fatal_failed.swap(true, Ordering::SeqCst) {
            return;
        }
        *lock_mutex(&self.fatal_message) = message.clone();
        log_error(&format!("recording: {message}"));
    }

    fn fatal_message(&self) -> String {
        lock_mutex(&self.fatal_message).clone()
    }

    fn release_staging(&self, entry: &Arc<StagingEntry>) {
        let mut device = lock_mutex(&self.device);
        device.staging_graveyard.push(Arc::clone(entry));
    }
}

impl AudioSink for Recorder {
    fn on_audio_data(&self, data: Option<&[u8]>, bytes: usize, qpc: i64) {
        Recorder::on_audio_data(self, data, bytes, qpc);
    }
}

pub(super) struct RecorderSession {
    recorder: Option<Arc<Recorder>>,
}

impl CaptureSession for RecorderSession {
    fn stop(&mut self) -> CaptureResult {
        match self.recorder.take() {
            Some(recorder) => recorder.stop(),
            None => CaptureResult::default(),
        }
    }

    fn fatal_failed(&self) -> bool {
        self.recorder
            .as_ref()
            .is_some_and(|recorder| recorder.fatal_failed.load(Ordering::SeqCst))
    }

    fn fatal_message(&self) -> String {
        self.recorder
            .as_ref()
            .map_or_else(String::new, |recorder| recorder.fatal_message())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if !self.stopped.load(Ordering::SeqCst) {
            let _ = self.stop();
        }
    }
}

impl Drop for RecorderSession {
    fn drop(&mut self) {
        if let Some(recorder) = self.recorder.take() {
            let _ = recorder.stop();
        }
    }
}

pub(super) struct WindowsMediaBackend {
    is_wine: bool,
}

impl WindowsMediaBackend {
    pub(super) fn new(is_wine: bool) -> Self {
        Self { is_wine }
    }
}

impl MediaBackend for WindowsMediaBackend {
    fn start_capture(&self, config: &CaptureConfig) -> Result<Box<dyn CaptureSession>, String> {
        let recorder = Arc::new(Recorder::new(config.clone()));
        recorder.start(self.is_wine)?;
        Ok(Box::new(RecorderSession {
            recorder: Some(recorder),
        }))
    }

    fn probe_media(&self, path: &Path) -> MediaInfo {
        remux::probe_media(path)
    }

    fn remux_media(
        &self,
        src: &Path,
        dst: &Path,
        format: &str,
        encode: &str,
        crf: i32,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        remux::remux_media(src, dst, format, encode, crf, cancel)
    }

    fn shutdown(&self) {
        audio::instance().shutdown();
    }
}

fn is_four_byte_format(format: u32) -> bool {
    format == win::D3DFMT_X8R8G8B8 || format == win::D3DFMT_A8R8G8B8
}

fn device_get_back_buffer(device: *mut c_void, out: *mut *mut c_void) -> i32 {
    let slot = unsafe { win::vtable_slot(device, 18) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let func: unsafe extern "system" fn(*mut c_void, u32, u32, i32, *mut *mut c_void) -> i32 =
        unsafe { std::mem::transmute(slot) };
    unsafe { func(device, 0, 0, win::D3DBACKBUFFER_TYPE_MONO, out) }
}

fn device_create_render_target(
    device: *mut c_void,
    width: u32,
    height: u32,
    format: u32,
    out: *mut *mut c_void,
) -> i32 {
    let slot = unsafe { win::vtable_slot(device, 28) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let func: unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        u32,
        i32,
        u32,
        i32,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> i32 = unsafe { std::mem::transmute(slot) };
    unsafe {
        func(
            device,
            width,
            height,
            format,
            win::D3DMULTISAMPLE_NONE,
            0,
            0,
            out,
            ptr::null_mut(),
        )
    }
}

fn device_get_render_target_data(
    device: *mut c_void,
    render_target: *mut c_void,
    dest_surface: *mut c_void,
) -> i32 {
    let slot = unsafe { win::vtable_slot(device, 32) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let func: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32 =
        unsafe { std::mem::transmute(slot) };
    unsafe { func(device, render_target, dest_surface) }
}

fn device_stretch_rect(
    device: *mut c_void,
    source: *mut c_void,
    dest: *mut c_void,
    filter: i32,
) -> i32 {
    let slot = unsafe { win::vtable_slot(device, 34) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let func: unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const c_void,
        *mut c_void,
        *const c_void,
        i32,
    ) -> i32 = unsafe { std::mem::transmute(slot) };
    unsafe { func(device, source, ptr::null(), dest, ptr::null(), filter) }
}

fn device_create_offscreen_surface(
    device: *mut c_void,
    width: u32,
    height: u32,
    format: u32,
    out: *mut *mut c_void,
) -> i32 {
    let slot = unsafe { win::vtable_slot(device, 36) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let func: unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        u32,
        u32,
        *mut *mut c_void,
        *mut *mut c_void,
    ) -> i32 = unsafe { std::mem::transmute(slot) };
    unsafe {
        func(
            device,
            width,
            height,
            format,
            win::D3DPOOL_SYSTEMMEM,
            out,
            ptr::null_mut(),
        )
    }
}

fn surface_get_desc(surface: *mut c_void, desc: *mut D3dSurfaceDesc) -> i32 {
    let slot = unsafe { win::vtable_slot(surface, 12) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let func: unsafe extern "system" fn(*mut c_void, *mut D3dSurfaceDesc) -> i32 =
        unsafe { std::mem::transmute(slot) };
    unsafe { func(surface, desc) }
}

fn surface_lock_rect(surface: *mut c_void, locked: *mut D3dLockedRect, flags: u32) -> i32 {
    let slot = unsafe { win::vtable_slot(surface, 13) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let func: unsafe extern "system" fn(
        *mut c_void,
        *mut D3dLockedRect,
        *const c_void,
        u32,
    ) -> i32 = unsafe { std::mem::transmute(slot) };
    unsafe { func(surface, locked, ptr::null(), flags) }
}

fn surface_unlock_rect(surface: *mut c_void) -> i32 {
    let slot = unsafe { win::vtable_slot(surface, 14) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let func: unsafe extern "system" fn(*mut c_void) -> i32 = unsafe { std::mem::transmute(slot) };
    unsafe { func(surface) }
}

fn drain_staging_graveyard(device: &mut DeviceState) {
    if device.staging_graveyard.is_empty() {
        return;
    }
    let graveyard = std::mem::take(&mut device.staging_graveyard);
    for entry in graveyard {
        // Discard surfaces from an older pool generation (resolution/fallback
        // change or device loss).
        if device.staging_width != 0
            && entry.width == device.staging_width
            && entry.height == device.staging_height
            && entry.format == device.staging_format
        {
            device.staging.push(entry);
        }
    }
}

fn acquire_staging(
    device: &mut DeviceState,
    device_ptr: *mut c_void,
    width: u32,
    height: u32,
    format: u32,
) -> Option<Arc<StagingEntry>> {
    let key_match = device.staging_width == width
        && device.staging_height == height
        && device.staging_format == format;
    if !key_match {
        device.staging.clear();
        device.staging_width = width;
        device.staging_height = height;
        device.staging_format = format;
        for _ in 0..STAGING_POOL_SIZE {
            let mut surface: *mut c_void = ptr::null_mut();
            let hr =
                device_create_offscreen_surface(device_ptr, width, height, format, &mut surface);
            if hr < 0 || surface.is_null() {
                log_warn(&format!(
                    "capture: failed to create readback surface {}x{} ({})",
                    width,
                    height,
                    win::hex_hr(hr)
                ));
                device.staging.clear();
                device.staging_width = 0;
                device.staging_height = 0;
                device.staging_format = win::D3DFMT_UNKNOWN;
                return None;
            }
            device
                .staging
                .push(Arc::new(StagingEntry::new(surface, width, height, format)));
        }
    }
    device.staging.pop()
}

fn ensure_scaled_target(
    device: &mut DeviceState,
    device_ptr: *mut c_void,
    width: u32,
    height: u32,
    format: u32,
) -> bool {
    if !device.scaled_rt.is_null()
        && device.scaled_width == width
        && device.scaled_height == height
        && device.scaled_format == format
    {
        return true;
    }
    if !device.scaled_rt.is_null() {
        unsafe {
            win::com_release(device.scaled_rt);
        }
        device.scaled_rt = ptr::null_mut();
    }
    device.scaled_width = width;
    device.scaled_height = height;
    device.scaled_format = format;
    let mut surface: *mut c_void = ptr::null_mut();
    let hr = device_create_render_target(device_ptr, width, height, format, &mut surface);
    if hr < 0 || surface.is_null() {
        if !surface.is_null() {
            unsafe {
                win::com_release(surface);
            }
        }
        device.scaled_rt = ptr::null_mut();
        device.scaled_width = 0;
        device.scaled_height = 0;
        device.scaled_format = win::D3DFMT_UNKNOWN;
        return false;
    }
    device.scaled_rt = surface;
    true
}

fn ensure_fallback_target(
    device: &mut DeviceState,
    device_ptr: *mut c_void,
    width: u32,
    height: u32,
    format: u32,
) -> bool {
    if !device.fallback_rt.is_null()
        && device.fallback_width == width
        && device.fallback_height == height
        && device.fallback_format == format
    {
        return true;
    }
    if !device.fallback_rt.is_null() {
        unsafe {
            win::com_release(device.fallback_rt);
        }
        device.fallback_rt = ptr::null_mut();
    }
    device.fallback_width = width;
    device.fallback_height = height;
    device.fallback_format = format;
    let mut surface: *mut c_void = ptr::null_mut();
    let hr = device_create_render_target(device_ptr, width, height, format, &mut surface);
    if hr < 0 || surface.is_null() {
        if !surface.is_null() {
            unsafe {
                win::com_release(surface);
            }
        }
        device.fallback_rt = ptr::null_mut();
        device.fallback_width = 0;
        device.fallback_height = 0;
        device.fallback_format = win::D3DFMT_UNKNOWN;
        return false;
    }
    device.fallback_rt = surface;
    true
}

impl Recorder {
    fn capture_frame(&self, device_ptr: *mut c_void) {
        if !self.accepting.load(Ordering::SeqCst) || device_ptr.is_null() {
            return;
        }
        let mut device = lock_mutex(&self.device);
        drain_staging_graveyard(&mut device);

        let qpc = win::qpc_now();
        let fps = if self.cfg.fps > 0 { self.cfg.fps } else { 60 };
        let interval_us = 1_000_000.0 / fps as f64;
        if device.next_capture_qpc != 0 {
            let early_us = win::qpc_delta_us(qpc, device.next_capture_qpc);
            if early_us > 2000.0 {
                return;
            }
        }

        let mut backbuffer: *mut c_void = ptr::null_mut();
        if device_get_back_buffer(device_ptr, &mut backbuffer) < 0 || backbuffer.is_null() {
            return;
        }

        let mut desc = D3dSurfaceDesc {
            format: 0,
            _pad: [0; 20],
            width: 0,
            height: 0,
        };
        if surface_get_desc(backbuffer, &mut desc) < 0
            || desc.width == 0
            || desc.height == 0
            || !is_four_byte_format(desc.format)
        {
            unsafe {
                win::com_release(backbuffer);
            }
            return;
        }

        let prof = profile_for(&self.cfg.quality);
        let (out_w, out_h) =
            compute_output_size(desc.width as i32, desc.height as i32, prof.cap720);
        let mut want_scale = (out_w != desc.width as i32 || out_h != desc.height as i32)
            && !device.scale_path_failed;
        let cap_w = if want_scale { out_w as u32 } else { desc.width };
        let cap_h = if want_scale {
            out_h as u32
        } else {
            desc.height
        };

        if want_scale && !ensure_scaled_target(&mut device, device_ptr, cap_w, cap_h, desc.format) {
            device.scale_path_failed = true;
            want_scale = false;
            log_warn(&format!(
                "capture: StretchRect unavailable for {}x{}; using direct readback",
                cap_w, cap_h
            ));
        }
        let acq_w = if want_scale { cap_w } else { desc.width };
        let acq_h = if want_scale { cap_h } else { desc.height };
        let entry = acquire_staging(&mut device, device_ptr, acq_w, acq_h, desc.format);
        let Some(entry) = entry else {
            self.frames_dropped.fetch_add(1, Ordering::SeqCst);
            unsafe {
                win::com_release(backbuffer);
            }
            return;
        };

        let mut hr = win::E_FAIL;
        if want_scale {
            let mut srh = device_stretch_rect(
                device_ptr,
                backbuffer,
                device.scaled_rt,
                win::D3DTEXF_LINEAR,
            );
            if srh < 0 {
                srh = device_stretch_rect(
                    device_ptr,
                    backbuffer,
                    device.scaled_rt,
                    win::D3DTEXF_NONE,
                );
            }
            if srh >= 0 {
                hr = device_get_render_target_data(device_ptr, device.scaled_rt, entry.surface);
                if hr < 0 {
                    device.scale_path_failed = true;
                    log_warn(&format!(
                        "capture: scaled surface readback failed ({}); using direct readback",
                        win::hex_hr(hr)
                    ));
                }
            } else {
                device.scale_path_failed = true;
                log_warn(&format!(
                    "capture: StretchRect failed ({}); using direct readback",
                    win::hex_hr(srh)
                ));
            }
        } else {
            hr = device_get_render_target_data(device_ptr, backbuffer, entry.surface);
            if hr < 0
                && ensure_fallback_target(
                    &mut device,
                    device_ptr,
                    desc.width,
                    desc.height,
                    desc.format,
                )
                && device_stretch_rect(
                    device_ptr,
                    backbuffer,
                    device.fallback_rt,
                    win::D3DTEXF_NONE,
                ) >= 0
            {
                hr = device_get_render_target_data(device_ptr, device.fallback_rt, entry.surface);
            }
        }

        if hr < 0 {
            device.staging.push(entry);
            let now = win::now_steady_seconds();
            if !device.readback_fail_logged || now - device.last_readback_fail_log > 3.0 {
                device.readback_fail_logged = true;
                device.last_readback_fail_log = now;
                log_warn(&format!(
                    "capture: frame readback failed ({}) {}x{} fmt={}",
                    win::hex_hr(hr),
                    desc.width,
                    desc.height,
                    desc.format
                ));
            }
            unsafe {
                win::com_release(backbuffer);
            }
            return;
        }

        if device.first_frame_qpc == 0 {
            device.first_frame_qpc = qpc;
            self.t0_qpc.store(qpc, Ordering::SeqCst);
        }
        let mut pts_us = win::qpc_delta_us(device.first_frame_qpc, qpc).round() as i64;
        if pts_us < 0 {
            pts_us = 0;
        }

        {
            let mut queue = lock_mutex(&self.queue);
            let width = entry.width as i32;
            let height = entry.height as i32;
            queue.video.push_back(QueuedFrame {
                staging: Arc::clone(&entry),
                width,
                height,
                pts_us,
            });
            self.frames_captured.fetch_add(1, Ordering::SeqCst);
            self.src_width.store(desc.width as i32, Ordering::SeqCst);
            self.src_height.store(desc.height as i32, Ordering::SeqCst);
        }
        drop(entry);
        unsafe {
            win::com_release(backbuffer);
        }

        if device.next_capture_qpc == 0 {
            device.next_capture_qpc = qpc + win::us_to_ticks(interval_us);
        } else {
            device.next_capture_qpc += win::us_to_ticks(interval_us);
            if win::qpc_delta_us(device.next_capture_qpc, qpc) > interval_us * 3.0 {
                device.next_capture_qpc = qpc + win::us_to_ticks(interval_us);
            }
        }
        self.queue_cv.notify_one();
    }

    fn init_pipeline(&self, enc: &mut EncoderState, first: &QueuedFrame) -> Result<(), String> {
        let prof = profile_for(&self.cfg.quality);
        let (out_w, out_h) = compute_output_size(first.width, first.height, prof.cap720);
        let mut p = MediaPipeline::new();
        p.src_w = first.width;
        p.src_h = first.height;
        p.out_w = out_w;
        p.out_h = out_h;
        if p.out_w <= 0 || p.out_h <= 0 {
            return Err(tr("rec.invalid_resolution").to_owned());
        }

        let dir = dir_name(&self.cfg.raw_path);
        if !dir.as_os_str().is_empty() {
            ensure_dir(&dir);
        }
        let url = cstring(&self.cfg.raw_path.to_string_lossy());
        let format_name = cstring("matroska");
        let mut fmt: *mut AvFormatContext = ptr::null_mut();
        let ret = unsafe {
            avformat_alloc_output_context2(
                &mut fmt,
                ptr::null(),
                format_name.as_ptr(),
                url.as_ptr(),
            )
        };
        if !fmt.is_null() {
            p.fmt = fmt;
        }
        if ret < 0 || fmt.is_null() {
            return Err(trf("rec.create_file_failed", &av_err_string(ret)));
        }

        let venc_name = cstring("libx264");
        let venc = unsafe { avcodec_find_encoder_by_name(venc_name.as_ptr()) };
        if venc.is_null() {
            return Err(tr("rec.libx264_missing").to_owned());
        }
        let vc = unsafe { avcodec_alloc_context3(venc) };
        if vc.is_null() {
            return Err(trf("rec.open_encoder_failed", &av_err_string(-12)));
        }
        p.vc = vc;
        let fps = if self.cfg.fps > 0 { self.cfg.fps } else { 60 };
        unsafe {
            (*vc).width = p.out_w;
            (*vc).height = p.out_h;
            (*vc).pix_fmt = AV_PIX_FMT_YUV420P;
            (*vc).time_base = AvRational {
                num: 1,
                den: 1_000_000,
            };
            (*vc).framerate = AvRational { num: fps, den: 1 };
            (*vc).gop_size = (fps * 2).max(1);
            (*vc).max_b_frames = 0;
            (*vc).thread_count = 1;
            (*vc).flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
        }
        let preset_key = cstring("preset");
        let preset_value = cstring(prof.x264_preset);
        let crf_key = cstring("crf");
        let crf_value = cstring(&prof.crf.to_string());
        let tune_key = cstring("tune");
        let tune_value = cstring("zerolatency");
        unsafe {
            av_opt_set(
                (*vc).priv_data,
                preset_key.as_ptr(),
                preset_value.as_ptr(),
                0,
            );
            av_opt_set((*vc).priv_data, crf_key.as_ptr(), crf_value.as_ptr(), 0);
            av_opt_set((*vc).priv_data, tune_key.as_ptr(), tune_value.as_ptr(), 0);
        }
        let ret = unsafe { avcodec_open2(vc, venc, ptr::null_mut()) };
        if ret < 0 {
            return Err(trf("rec.open_encoder_failed", &av_err_string(ret)));
        }
        let vs = unsafe { avformat_new_stream(fmt, ptr::null()) };
        if vs.is_null() {
            return Err(tr("rec.create_video_stream_failed").to_owned());
        }
        p.vs = vs;
        let ret = unsafe { avcodec_parameters_from_context((*vs).codecpar, vc) };
        if ret < 0 {
            return Err(trf("rec.copy_video_params_failed", &av_err_string(ret)));
        }
        unsafe {
            (*vs).time_base = (*vc).time_base;
            (*vs).avg_frame_rate = AvRational { num: fps, den: 1 };
            (*vs).r_frame_rate = AvRational { num: fps, den: 1 };
        }

        // Audio: convert captured format to planar float stereo 48 kHz and
        // encode AAC.
        {
            let meta = &mut enc.meta;
            if meta.audio_ok && meta.audio_format.valid() {
                if let Some(wfx) = meta.audio_format.wfx() {
                    let (in_fmt, _tag) = input_sample_format(&meta.audio_format);
                    if in_fmt == AV_SAMPLE_FMT_NONE
                        || wfx.n_channels == 0
                        || wfx.n_samples_per_sec == 0
                        || wfx.n_block_align == 0
                    {
                        meta.audio_error = trf(
                            "rec.unsupported_audio_format",
                            &meta.audio_format.describe(),
                        );
                        log_warn(&format!(
                            "audio: {}; continuing without audio",
                            meta.audio_error
                        ));
                    } else {
                        let mut in_layout = zeroed_channel_layout();
                        let mut out_layout = zeroed_channel_layout();
                        unsafe {
                            av_channel_layout_default(&mut in_layout, wfx.n_channels as c_int);
                            av_channel_layout_default(&mut out_layout, 2);
                        }
                        let mut ret = unsafe {
                            swr_alloc_set_opts2(
                                &mut p.swr,
                                &out_layout,
                                AV_SAMPLE_FMT_FLTP,
                                48_000,
                                &in_layout,
                                in_fmt,
                                wfx.n_samples_per_sec as c_int,
                                0,
                                ptr::null_mut(),
                            )
                        };
                        if ret >= 0 && !p.swr.is_null() {
                            ret = unsafe { swr_init(p.swr) };
                        }
                        unsafe {
                            av_channel_layout_uninit(&mut in_layout);
                            av_channel_layout_uninit(&mut out_layout);
                        }
                        if ret < 0 || p.swr.is_null() {
                            meta.audio_error =
                                trf("rec.configure_audio_failed", &av_err_string(ret));
                            log_warn(&format!(
                                "audio: {}; continuing without audio",
                                meta.audio_error
                            ));
                            if !p.swr.is_null() {
                                unsafe {
                                    swr_free(&mut p.swr);
                                }
                            }
                        } else {
                            let aenc = unsafe { avcodec_find_encoder(AV_CODEC_ID_AAC) };
                            if aenc.is_null() {
                                meta.audio_error = tr("rec.aac_missing").to_owned();
                                log_warn(&format!(
                                    "audio: {}; continuing without audio",
                                    meta.audio_error
                                ));
                            } else {
                                let ac = unsafe { avcodec_alloc_context3(aenc) };
                                if ac.is_null() {
                                    meta.audio_error =
                                        trf("rec.open_aac_failed", &av_err_string(-12));
                                    log_warn(&format!(
                                        "audio: {}; continuing without audio",
                                        meta.audio_error
                                    ));
                                } else {
                                    p.ac = ac;
                                    unsafe {
                                        (*ac).sample_rate = 48_000;
                                        av_channel_layout_default(&mut (*ac).ch_layout, 2);
                                        (*ac).sample_fmt = AV_SAMPLE_FMT_FLTP;
                                        (*ac).bit_rate = if self.cfg.audio_bitrate > 0 {
                                            self.cfg.audio_bitrate as i64
                                        } else {
                                            192_000
                                        };
                                        (*ac).time_base = AvRational {
                                            num: 1,
                                            den: 48_000,
                                        };
                                        (*ac).flags |= AV_CODEC_FLAG_GLOBAL_HEADER;
                                    }
                                    let ret = unsafe { avcodec_open2(ac, aenc, ptr::null_mut()) };
                                    if ret < 0 {
                                        meta.audio_error =
                                            trf("rec.open_aac_failed", &av_err_string(ret));
                                        log_warn(&format!(
                                            "audio: {}; continuing without audio",
                                            meta.audio_error
                                        ));
                                        unsafe {
                                            avcodec_free_context(&mut p.ac);
                                        }
                                    } else {
                                        let as_ = unsafe { avformat_new_stream(fmt, ptr::null()) };
                                        if as_.is_null() {
                                            meta.audio_error =
                                                tr("rec.create_audio_stream_failed").to_owned();
                                            unsafe {
                                                avcodec_free_context(&mut p.ac);
                                            }
                                        } else {
                                            p.as_ = as_;
                                            let ret = unsafe {
                                                avcodec_parameters_from_context(
                                                    (*as_).codecpar,
                                                    p.ac,
                                                )
                                            };
                                            if ret < 0 {
                                                meta.audio_error = trf(
                                                    "rec.copy_audio_params_failed",
                                                    &av_err_string(ret),
                                                );
                                                unsafe {
                                                    avcodec_free_context(&mut p.ac);
                                                }
                                            } else {
                                                unsafe {
                                                    (*as_).time_base = (*p.ac).time_base;
                                                }
                                                p.in_fmt = in_fmt;
                                                p.in_rate = wfx.n_samples_per_sec as i32;
                                                p.in_channels = wfx.n_channels as i32;
                                                p.in_block = wfx.n_block_align as i32;
                                                p.audio_enabled = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let sws = unsafe {
            sws_getContext(
                first.width,
                first.height,
                AV_PIX_FMT_BGRA,
                p.out_w,
                p.out_h,
                AV_PIX_FMT_YUV420P,
                prof.sws_flags,
                ptr::null(),
                ptr::null(),
                ptr::null(),
            )
        };
        if sws.is_null() {
            return Err(tr("rec.create_converter_failed").to_owned());
        }
        p.sws = sws;
        let vf = unsafe { av_frame_alloc() };
        if vf.is_null() {
            return Err(trf("rec.alloc_video_frame_failed", &av_err_string(-12)));
        }
        p.vf = vf;
        unsafe {
            (*vf).format = AV_PIX_FMT_YUV420P;
            (*vf).width = p.out_w;
            (*vf).height = p.out_h;
        }
        let ret = unsafe { av_frame_get_buffer(vf, 32) };
        if ret < 0 {
            return Err(trf("rec.alloc_video_frame_failed", &av_err_string(ret)));
        }
        if p.audio_enabled && !p.ac.is_null() {
            let af = unsafe { av_frame_alloc() };
            if af.is_null() {
                return Err(trf("rec.alloc_audio_frame_failed", &av_err_string(-12)));
            }
            p.af = af;
            unsafe {
                (*af).format = AV_SAMPLE_FMT_FLTP;
                (*af).sample_rate = 48_000;
                av_channel_layout_default(&mut (*af).ch_layout, 2);
                (*af).nb_samples = 1024;
            }
            let ret = unsafe { av_frame_get_buffer(af, 0) };
            if ret < 0 {
                return Err(trf("rec.alloc_audio_frame_failed", &av_err_string(ret)));
            }
        }
        let pkt = unsafe { av_packet_alloc() };
        if pkt.is_null() {
            return Err(tr("rec.alloc_packet_failed").to_owned());
        }
        p.pkt = pkt;

        let ret = unsafe { avio_open(ptr::addr_of_mut!((*fmt).pb), url.as_ptr(), AVIO_FLAG_WRITE) };
        if ret < 0 {
            return Err(trf("rec.open_capture_failed", &av_err_string(ret)));
        }
        let ret = unsafe { avformat_write_header(fmt, ptr::null_mut()) };
        if ret < 0 {
            return Err(trf("rec.write_header_failed", &av_err_string(ret)));
        }
        p.header_written = true;
        self.out_width.store(p.out_w, Ordering::SeqCst);
        self.out_height.store(p.out_h, Ordering::SeqCst);
        enc.meta.audio_ok = p.audio_enabled;
        let audio_label = if p.audio_enabled {
            format!(
                "{} [{}]",
                enc.meta.audio_desc,
                enc.meta.audio_format.describe()
            )
        } else {
            "no audio".to_owned()
        };
        log_info(&format!(
            "recording: pipeline ready {}x{} {}fps profile={} preset={} threads=1 source={}x{} audio={}",
            p.out_w,
            p.out_h,
            fps,
            self.cfg.quality,
            prof.x264_preset,
            first.width,
            first.height,
            audio_label
        ));
        enc.pipeline = Some(p);
        Ok(())
    }

    fn process_video_frame(&self, enc: &mut EncoderState, frame: &QueuedFrame) {
        let (src_w, src_h, vf, sws, vc, vs, pkt, fmt) = match enc.pipeline.as_ref() {
            Some(p) => (p.src_w, p.src_h, p.vf, p.sws, p.vc, p.vs, p.pkt, p.fmt),
            None => return,
        };
        let surface = frame.staging.surface;
        if frame.width != src_w || frame.height != src_h || surface.is_null() {
            self.release_staging(&frame.staging);
            self.frames_dropped.fetch_add(1, Ordering::SeqCst);
            return;
        }
        let mut locked = D3dLockedRect {
            pitch: 0,
            bits: ptr::null_mut(),
        };
        let lr = surface_lock_rect(surface, &mut locked, win::D3DLOCK_READONLY);
        if lr < 0 || locked.bits.is_null() {
            self.release_staging(&frame.staging);
            self.frames_dropped.fetch_add(1, Ordering::SeqCst);
            return;
        }
        unsafe {
            let _ = av_frame_make_writable(vf);
            let src: [*const u8; 1] = [locked.bits as *const u8];
            let src_stride: [c_int; 1] = [locked.pitch];
            sws_scale(
                sws,
                src.as_ptr(),
                src_stride.as_ptr(),
                0,
                frame.height,
                (*vf).data.as_ptr(),
                (*vf).linesize.as_ptr(),
            );
        }
        let _ = surface_unlock_rect(surface);
        self.release_staging(&frame.staging);

        let mut pts = frame.pts_us;
        if pts <= enc.last_video_pts_us {
            pts = enc.last_video_pts_us + 1000;
        }
        enc.last_video_pts_us = pts;
        unsafe {
            (*vf).pts = pts;
        }
        let ret = unsafe { avcodec_send_frame(vc, vf) };
        if ret < 0 {
            self.fail_pipeline(trf("rec.send_video_failed", &av_err_string(ret)));
            return;
        }
        loop {
            let ret = unsafe { avcodec_receive_packet(vc, pkt) };
            if ret == AVERROR_EAGAIN || ret == AVERROR_EOF {
                break;
            }
            if ret < 0 {
                self.fail_pipeline(trf("rec.video_encoder_error", &av_err_string(ret)));
                return;
            }
            unsafe {
                av_packet_rescale_ts(pkt, (*vc).time_base, (*vs).time_base);
                (*pkt).stream_index = (*vs).index;
            }
            let wr = unsafe { av_interleaved_write_frame(fmt, pkt) };
            unsafe {
                av_packet_unref(pkt);
            }
            if wr < 0 {
                self.fail_pipeline(trf("rec.write_video_failed", &av_err_string(wr)));
                return;
            }
            enc.frames_encoded = enc.frames_encoded.wrapping_add(1);
        }
    }

    fn process_audio_chunk(&self, enc: &mut EncoderState, chunk: &AudioChunk) {
        let (swr, in_block, in_rate) = match enc.pipeline.as_ref() {
            Some(p) => {
                if !p.audio_enabled || p.swr.is_null() {
                    return;
                }
                (p.swr, p.in_block, p.in_rate)
            }
            None => return,
        };
        if in_block <= 0 || in_rate <= 0 {
            return;
        }
        let chunk_bytes = &chunk.bytes;
        let input_bytes = chunk_bytes.len();
        if input_bytes == 0 {
            return;
        }

        let combined = if enc.input_carry.is_empty() {
            None
        } else {
            let mut buffer = std::mem::take(&mut enc.combined);
            buffer.clear();
            let need = enc.input_carry.len() + input_bytes;
            if buffer.capacity() < need {
                buffer.reserve(need);
            }
            buffer.extend_from_slice(&enc.input_carry);
            buffer.extend_from_slice(chunk_bytes);
            Some(buffer)
        };
        let data: &[u8] = match &combined {
            Some(buffer) => buffer.as_slice(),
            None => chunk_bytes.as_slice(),
        };
        let frames = data.len() / in_block as usize;
        let used = frames * in_block as usize;
        if frames == 0 {
            enc.input_carry.clear();
            enc.input_carry.extend_from_slice(data);
            if let Some(buffer) = combined {
                enc.combined = buffer;
            }
            return;
        }
        if used < data.len() {
            enc.input_carry.clear();
            enc.input_carry.extend_from_slice(&data[used..]);
        } else {
            enc.input_carry.clear();
        }

        let t0 = self.t0_qpc.load(Ordering::SeqCst);
        if t0 <= 0 {
            if let Some(buffer) = combined {
                enc.combined = buffer;
            }
            return;
        }
        let duration_us = frames as f64 * 1_000_000.0 / in_rate as f64;
        let duration_ticks = win::us_to_ticks(duration_us);
        if !enc.audio_started {
            let mut start_rel_us = win::qpc_delta_us(t0, chunk.qpc).round() as i64 + AUDIO_LEAD_US;
            if start_rel_us < 0 {
                start_rel_us = 0;
            }
            let lead_samples = (start_rel_us * 48_000 / 1_000_000) as i32;
            if lead_samples > 0 {
                append_silence(enc, lead_samples);
            }
            enc.audio_started = true;
            enc.audio_expected_end_qpc = chunk.qpc + duration_ticks;
        } else {
            let gap_us = win::qpc_delta_us(enc.audio_expected_end_qpc, chunk.qpc);
            if gap_us > AUDIO_GAP_THRESHOLD_US {
                let gap_samples = ((gap_us as i64) * 48_000 / 1_000_000) as i32;
                if gap_samples > 0 {
                    append_silence(enc, gap_samples);
                }
            }
            enc.audio_expected_end_qpc = chunk.qpc + duration_ticks;
        }

        let delay = unsafe { swr_get_delay(swr, in_rate as i64) };
        let max_out =
            unsafe { av_rescale_rnd(delay + frames as i64, 48_000, in_rate as i64, AV_ROUND_UP) }
                as i32
                + 32;
        if max_out > 0 {
            let needed = max_out as usize;
            if enc.tmp_left.len() < needed {
                enc.tmp_left.resize(needed, 0.0);
            }
            if enc.tmp_right.len() < needed {
                enc.tmp_right.resize(needed, 0.0);
            }
        }
        let mut out_ptrs: [*mut u8; 2] = [
            enc.tmp_left.as_mut_ptr().cast::<u8>(),
            enc.tmp_right.as_mut_ptr().cast::<u8>(),
        ];
        let in_ptrs: [*const u8; 1] = [data.as_ptr()];
        let got = unsafe {
            swr_convert(
                swr,
                out_ptrs.as_mut_ptr(),
                max_out,
                in_ptrs.as_ptr(),
                frames as c_int,
            )
        };
        if got < 0 {
            static SWR_ERROR_LOGGED: AtomicBool = AtomicBool::new(false);
            if !SWR_ERROR_LOGGED.swap(true, Ordering::SeqCst) {
                log_warn(&format!(
                    "audio: conversion failed ({})",
                    av_err_string(got)
                ));
            }
            if let Some(buffer) = combined {
                enc.combined = buffer;
            }
            return;
        }
        if got > 0 {
            let count = got as usize;
            if count <= enc.tmp_left.len() && count <= enc.tmp_right.len() {
                enc.conv_left.extend_from_slice(&enc.tmp_left[..count]);
                enc.conv_right.extend_from_slice(&enc.tmp_right[..count]);
            }
        }
        if let Some(buffer) = combined {
            enc.combined = buffer;
        }
        self.emit_audio_frames(enc, false);
    }

    fn emit_audio_frames(&self, enc: &mut EncoderState, pad_remainder: bool) {
        let (ac, af, pkt, fmt, as_) = match enc.pipeline.as_ref() {
            Some(p) => {
                if !p.audio_enabled || p.ac.is_null() {
                    return;
                }
                (p.ac, p.af, p.pkt, p.fmt, p.as_)
            }
            None => return,
        };
        if pad_remainder {
            let avail = enc.conv_left.len().saturating_sub(enc.conv_head);
            let rem = avail % 1024;
            if rem != 0 {
                append_silence(enc, (1024 - rem) as i32);
            }
        }
        while enc.conv_left.len() >= enc.conv_head + 1024
            && enc.conv_right.len() >= enc.conv_head + 1024
        {
            if self.fatal_failed.load(Ordering::SeqCst) {
                return;
            }
            unsafe {
                let _ = av_frame_make_writable(af);
                ptr::copy_nonoverlapping(
                    enc.conv_left.as_ptr().add(enc.conv_head),
                    (*af).data[0].cast::<f32>(),
                    1024,
                );
                ptr::copy_nonoverlapping(
                    enc.conv_right.as_ptr().add(enc.conv_head),
                    (*af).data[1].cast::<f32>(),
                    1024,
                );
                (*af).pts = enc.audio_emitted_samples;
                (*af).nb_samples = 1024;
            }
            let ret = unsafe { avcodec_send_frame(ac, af) };
            if ret < 0 {
                self.fail_pipeline(trf("rec.send_audio_failed", &av_err_string(ret)));
                return;
            }
            enc.audio_emitted_samples += 1024;
            enc.conv_head += 1024;
            loop {
                let r = unsafe { avcodec_receive_packet(ac, pkt) };
                if r == AVERROR_EAGAIN || r == AVERROR_EOF {
                    break;
                }
                if r < 0 {
                    self.fail_pipeline(trf("rec.audio_encoder_error", &av_err_string(r)));
                    return;
                }
                unsafe {
                    av_packet_rescale_ts(pkt, (*ac).time_base, (*as_).time_base);
                    (*pkt).stream_index = (*as_).index;
                }
                let wr = unsafe { av_interleaved_write_frame(fmt, pkt) };
                unsafe {
                    av_packet_unref(pkt);
                }
                if wr < 0 {
                    self.fail_pipeline(trf("rec.write_audio_failed", &av_err_string(wr)));
                    return;
                }
                enc.audio_packets_written = enc.audio_packets_written.wrapping_add(1);
            }
        }
        compact_audio_buffers(enc);
    }

    fn finalize_pipeline(&self, enc: &mut EncoderState) {
        let (audio_enabled, ac, as_, vc, vs, pkt, fmt) = match enc.pipeline.as_ref() {
            Some(p) => (p.audio_enabled, p.ac, p.as_, p.vc, p.vs, p.pkt, p.fmt),
            None => return,
        };
        if !self.fatal_failed.load(Ordering::SeqCst) {
            if audio_enabled && !ac.is_null() {
                self.emit_audio_frames(enc, true);
                if !self.fatal_failed.load(Ordering::SeqCst) {
                    unsafe {
                        avcodec_send_frame(ac, ptr::null());
                    }
                    loop {
                        let r = unsafe { avcodec_receive_packet(ac, pkt) };
                        if r == AVERROR_EAGAIN || r == AVERROR_EOF {
                            break;
                        }
                        if r < 0 {
                            self.fail_pipeline(trf("rec.finalize_audio_failed", &av_err_string(r)));
                            break;
                        }
                        unsafe {
                            av_packet_rescale_ts(pkt, (*ac).time_base, (*as_).time_base);
                            (*pkt).stream_index = (*as_).index;
                        }
                        let wr = unsafe { av_interleaved_write_frame(fmt, pkt) };
                        unsafe {
                            av_packet_unref(pkt);
                        }
                        if wr < 0 {
                            self.fail_pipeline(trf("rec.write_audio_failed", &av_err_string(wr)));
                            break;
                        }
                        enc.audio_packets_written = enc.audio_packets_written.wrapping_add(1);
                    }
                }
            }
            if !self.fatal_failed.load(Ordering::SeqCst) && !vc.is_null() {
                unsafe {
                    avcodec_send_frame(vc, ptr::null());
                }
                loop {
                    let r = unsafe { avcodec_receive_packet(vc, pkt) };
                    if r == AVERROR_EAGAIN || r == AVERROR_EOF {
                        break;
                    }
                    if r < 0 {
                        self.fail_pipeline(trf("rec.finalize_video_failed", &av_err_string(r)));
                        break;
                    }
                    unsafe {
                        av_packet_rescale_ts(pkt, (*vc).time_base, (*vs).time_base);
                        (*pkt).stream_index = (*vs).index;
                    }
                    let wr = unsafe { av_interleaved_write_frame(fmt, pkt) };
                    unsafe {
                        av_packet_unref(pkt);
                    }
                    if wr < 0 {
                        self.fail_pipeline(trf("rec.write_video_failed", &av_err_string(wr)));
                        break;
                    }
                    enc.frames_encoded = enc.frames_encoded.wrapping_add(1);
                }
            }
        }
        let header_written = enc
            .pipeline
            .as_ref()
            .is_some_and(|p| p.header_written && !p.fmt.is_null());
        if header_written {
            let wr = unsafe { av_write_trailer(fmt) };
            if wr < 0 && !self.fatal_failed.load(Ordering::SeqCst) {
                enc.write_error = trf("rec.finalize_capture_failed", &av_err_string(wr));
            }
        }
        enc.pipeline = None;
    }

    fn encode_loop(self: &Arc<Self>) {
        unsafe {
            win::SetThreadPriority(win::GetCurrentThread(), win::THREAD_PRIORITY_BELOW_NORMAL);
        }
        loop {
            let mut video_frame: Option<QueuedFrame> = None;
            let mut audio_batch: Vec<AudioChunk> = Vec::with_capacity(AUDIO_BATCH_PER_LOOP);
            let has_pipeline = self.pipeline_present.load(Ordering::SeqCst);
            let break_loop;
            {
                let mut queue = lock_mutex(&self.queue);
                if queue.video.is_empty() && !queue.stopping {
                    queue = self
                        .queue_cv
                        .wait_while(queue, |q| !q.stopping && q.video.is_empty())
                        .unwrap_or_else(|poison| poison.into_inner());
                }
                if queue.video.is_empty()
                    && queue.stopping
                    && (queue.audio.is_empty() || !has_pipeline)
                {
                    break_loop = true;
                } else {
                    break_loop = false;
                    if let Some(frame) = queue.video.pop_front() {
                        video_frame = Some(frame);
                    }
                    if has_pipeline || queue.stopping {
                        while audio_batch.len() < AUDIO_BATCH_PER_LOOP {
                            let Some(chunk) = queue.audio.pop_front() else {
                                break;
                            };
                            audio_batch.push(chunk);
                        }
                    }
                }
            }
            if break_loop {
                break;
            }

            if let Some(frame) = video_frame {
                if !self.pipeline_present.load(Ordering::SeqCst)
                    && !self.fatal_failed.load(Ordering::SeqCst)
                {
                    let result = {
                        let mut enc = lock_mutex(&self.encoder);
                        self.init_pipeline(&mut enc, &frame)
                    };
                    match result {
                        Ok(()) => {
                            self.pipeline_present.store(true, Ordering::SeqCst);
                        }
                        Err(error) => {
                            self.fail_pipeline(error);
                        }
                    }
                }
                if self.pipeline_present.load(Ordering::SeqCst) {
                    let mut enc = lock_mutex(&self.encoder);
                    self.process_video_frame(&mut enc, &frame);
                } else {
                    self.release_staging(&frame.staging);
                    drop(frame);
                }
            }

            if !audio_batch.is_empty() {
                if self.pipeline_present.load(Ordering::SeqCst)
                    && !self.fatal_failed.load(Ordering::SeqCst)
                {
                    let mut enc = lock_mutex(&self.encoder);
                    for chunk in &audio_batch {
                        self.process_audio_chunk(&mut enc, chunk);
                    }
                }
                let mut queue = lock_mutex(&self.queue);
                for chunk in audio_batch {
                    let capacity = chunk.bytes.capacity();
                    if capacity > 0 && capacity <= 131_072 && queue.audio_free.len() < 32 {
                        queue.audio_free.push(chunk.bytes);
                    }
                }
            }
        }

        if self.pipeline_present.load(Ordering::SeqCst) && !self.fatal_failed.load(Ordering::SeqCst)
        {
            loop {
                let chunk = {
                    let mut queue = lock_mutex(&self.queue);
                    queue.audio.pop_front()
                };
                let Some(chunk) = chunk else {
                    break;
                };
                let mut enc = lock_mutex(&self.encoder);
                self.process_audio_chunk(&mut enc, &chunk);
            }
        }

        if self.pipeline_present.load(Ordering::SeqCst) {
            let mut enc = lock_mutex(&self.encoder);
            self.finalize_pipeline(&mut enc);
            self.pipeline_present.store(false, Ordering::SeqCst);
        }

        // Return remaining staging entries so COM surfaces are released with
        // the device still alive.
        let mut device = lock_mutex(&self.device);
        let graveyard = std::mem::take(&mut device.staging_graveyard);
        for entry in graveyard {
            device.staging.push(entry);
        }
    }
}

fn compact_audio_buffers(enc: &mut EncoderState) {
    if enc.conv_head == 0 {
        return;
    }
    if enc.conv_head >= enc.conv_left.len() && enc.conv_head >= enc.conv_right.len() {
        enc.conv_left.clear();
        enc.conv_right.clear();
        enc.conv_head = 0;
        return;
    }
    if enc.conv_head >= 16_384 {
        let cut_left = enc.conv_head.min(enc.conv_left.len());
        let cut_right = enc.conv_head.min(enc.conv_right.len());
        enc.conv_left.drain(..cut_left);
        enc.conv_right.drain(..cut_right);
        enc.conv_head = 0;
    }
}

fn append_silence(enc: &mut EncoderState, samples: i32) {
    if samples <= 0 {
        return;
    }
    let samples = samples.min(MAX_SILENCE_SAMPLES);
    compact_audio_buffers(enc);
    let count = samples as usize;
    let left_len = enc.conv_left.len() + count;
    enc.conv_left.resize(left_len, 0.0);
    let right_len = enc.conv_right.len() + count;
    enc.conv_right.resize(right_len, 0.0);
}
