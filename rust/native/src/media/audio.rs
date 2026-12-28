//! WASAPI process/device loopback and Wine mmdevapi hook audio capture.
//!
//! Mirrors native/src/audio_capture.cpp. The Wine path hooks the shared-mode
//! IAudioRenderClient vtable to mirror the game's rendered output; native
//! Windows uses ActivateAudioInterfaceAsync process loopback with a device
//! loopback fallback.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;
use std::slice;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use match_recorder_core::i18n::{format as trf_raw, translate as tr, TextArg};

use super::ffi::WaveFormatEx;
use super::win::{self, Guid, Handle, Hresult};
use super::{cstring, log_info, log_warn};

fn lock_mutex<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn trf(key: &str, detail: &str) -> String {
    trf_raw(key, &[TextArg::Str(detail)])
}

pub trait AudioSink: Send + Sync {
    /// `data == None` means silence lasting `bytes / blockAlign` frames.
    fn on_audio_data(&self, data: Option<&[u8]>, bytes: usize, qpc: i64);
}

#[derive(Debug, Clone, Default)]
pub struct AudioFormat {
    pub raw: Vec<u8>,
}

impl AudioFormat {
    pub fn wfx(&self) -> Option<WaveFormatEx> {
        if self.raw.len() < size_of::<WaveFormatEx>() {
            return None;
        }
        Some(unsafe { ptr::read_unaligned(self.raw.as_ptr() as *const WaveFormatEx) })
    }

    #[allow(dead_code)]
    pub fn tag(&self) -> u16 {
        self.wfx().map_or(0, |w| w.w_format_tag)
    }

    #[allow(dead_code)]
    pub fn channels(&self) -> u16 {
        self.wfx().map_or(0, |w| w.n_channels)
    }

    pub fn sample_rate(&self) -> u32 {
        self.wfx().map_or(0, |w| w.n_samples_per_sec)
    }

    pub fn block_align(&self) -> u16 {
        self.wfx().map_or(0, |w| w.n_block_align)
    }

    #[allow(dead_code)]
    pub fn bits_per_sample(&self) -> u16 {
        self.wfx().map_or(0, |w| w.w_bits_per_sample)
    }

    pub fn valid(&self) -> bool {
        self.wfx()
            .is_some_and(|w| w.n_channels > 0 && w.n_samples_per_sec > 0 && w.n_block_align > 0)
    }

    pub fn describe(&self) -> String {
        let Some(w) = self.wfx() else {
            return "unknown".to_owned();
        };
        let tag = w.w_format_tag;
        let channels = w.n_channels;
        let rate = w.n_samples_per_sec;
        let bits = w.w_bits_per_sample;
        let block = w.n_block_align;
        format!("tag={tag} ch={channels} rate={rate} bits={bits} block={block}")
    }

    pub fn from_wfx_ptr(wfx: *const WaveFormatEx, extra_bytes: usize) -> Self {
        if wfx.is_null() {
            return Self::default();
        }
        let header = unsafe { ptr::read_unaligned(wfx) };
        let cb = header.cb_size as usize;
        let total = size_of::<WaveFormatEx>() + if extra_bytes >= cb { extra_bytes } else { cb };
        let bytes = unsafe { slice::from_raw_parts(wfx as *const u8, total) };
        Self {
            raw: bytes.to_vec(),
        }
    }
}

struct SendPtr(*mut c_void);

// COM/Win32 handles captured by the capture thread are synchronized by the
// surrounding stop/join protocol.
unsafe impl Send for SendPtr {}

pub struct AudioStart {
    pub format: AudioFormat,
    pub desc: String,
    pub only_game: bool,
}

struct WinResources {
    event: Handle,
    client: *mut c_void,
    capture: *mut c_void,
    block_align: u64,
}

unsafe impl Send for WinResources {}

struct CaptureThread {
    handle: JoinHandle<()>,
    done: Receiver<()>,
}

struct DoneSignal(Sender<()>);

impl Drop for DoneSignal {
    fn drop(&mut self) {
        let _ = self.0.send(());
    }
}

pub struct AudioCapture {
    active: AtomicBool,
    wine_capture: AtomicBool,
    running: AtomicBool,
    sink: Mutex<Option<Arc<dyn AudioSink>>>,
    win_resources: Mutex<Option<WinResources>>,
    capture_thread: Mutex<Option<CaptureThread>>,
}

static AUDIO_INSTANCE: OnceLock<AudioCapture> = OnceLock::new();

pub fn instance() -> &'static AudioCapture {
    AUDIO_INSTANCE.get_or_init(AudioCapture::new)
}

impl AudioCapture {
    fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            wine_capture: AtomicBool::new(false),
            running: AtomicBool::new(false),
            sink: Mutex::new(None),
            win_resources: Mutex::new(None),
            capture_thread: Mutex::new(None),
        }
    }

    pub fn start(&self, sink: Arc<dyn AudioSink>, is_wine: bool) -> Result<AudioStart, String> {
        if self.active.load(Ordering::SeqCst) {
            return Err(tr("audio.already_active").to_owned());
        }
        self.running.store(false, Ordering::SeqCst);
        let started = if is_wine {
            self.start_wine()
        } else {
            self.start_windows()
        };
        let started = match started {
            Ok(value) => value,
            Err(error) => {
                self.release_failed_start();
                return Err(error);
            }
        };

        *lock_mutex(&self.sink) = Some(sink);
        self.wine_capture.store(is_wine, Ordering::SeqCst);
        self.active.store(true, Ordering::SeqCst);

        if !is_wine {
            let (event_ptr, capture_ptr, block_align) = {
                let resources = lock_mutex(&self.win_resources);
                match resources.as_ref() {
                    Some(res) => (res.event, res.capture, res.block_align),
                    None => (ptr::null_mut(), ptr::null_mut(), 0),
                }
            };
            self.running.store(true, Ordering::SeqCst);
            let this = instance();
            let event_ptr = SendPtr(event_ptr);
            let capture_ptr = SendPtr(capture_ptr);
            let (done_tx, done_rx) = mpsc::channel();
            let spawned = thread::Builder::new()
                .name("match-recorder-audio".into())
                .spawn(move || {
                    let _done = DoneSignal(done_tx);
                    capture_thread_proc(this, event_ptr, capture_ptr, block_align);
                });
            match spawned {
                Ok(handle) => {
                    *lock_mutex(&self.capture_thread) = Some(CaptureThread {
                        handle,
                        done: done_rx,
                    });
                }
                Err(_) => {
                    self.running.store(false, Ordering::SeqCst);
                    let error = tr("audio.create_thread_failed").to_owned();
                    self.stop();
                    return Err(error);
                }
            }
        }

        log_info(&format!(
            "audio: capture started ({}, {}, game only={})",
            started.desc,
            started.format.describe(),
            if started.only_game { "yes" } else { "no" }
        ));
        Ok(started)
    }

    fn release_failed_start(&self) {
        let resources = lock_mutex(&self.win_resources).take();
        if let Some(res) = resources {
            unsafe {
                if !res.capture.is_null() {
                    win::com_release(res.capture);
                }
                if !res.client.is_null() {
                    win::com_release(res.client);
                }
                if !res.event.is_null() {
                    win::CloseHandle(res.event);
                }
            }
        }
    }

    fn start_wine(&self) -> Result<AudioStart, String> {
        ensure_wine_hook()?;
        let format = lock_mutex(wine_hook()).mix_format.clone();
        if !format.valid() {
            return Err(tr("audio.invalid_mix_format").to_owned());
        }
        Ok(AudioStart {
            format,
            desc: tr("audio.desc_wine").to_owned(),
            only_game: true,
        })
    }

    fn start_windows(&self) -> Result<AudioStart, String> {
        if !win::init_com_for_thread() {
            return Err(tr("audio.coinit_failed").to_owned());
        }
        match self.start_process_loopback() {
            Ok(started) => Ok(started),
            Err(process_err) => {
                log_warn(&format!(
                    "audio: process loopback unavailable ({}); using device loopback",
                    process_err
                ));
                match self.start_device_loopback() {
                    Ok(started) => Ok(started),
                    Err(device_err) => Err(format!("{process_err}; {device_err}")),
                }
            }
        }
    }

    fn start_process_loopback(&self) -> Result<AudioStart, String> {
        let mm = unsafe {
            let name = cstring("mmdevapi.dll");
            let handle = win::GetModuleHandleA(name.as_ptr());
            if handle.is_null() {
                win::LoadLibraryA(name.as_ptr())
            } else {
                handle
            }
        };
        if mm.is_null() {
            return Err(tr("audio.mmdevapi_load_failed").to_owned());
        }
        let proc = unsafe {
            let name = cstring("ActivateAudioInterfaceAsync");
            let mut proc = win::GetProcAddress(mm, name.as_ptr());
            if proc.is_null() {
                let legacy = cstring("_ActivateAudioInterfaceAsync@20");
                proc = win::GetProcAddress(mm, legacy.as_ptr());
            }
            proc
        };
        if proc.is_null() {
            return Err(tr("audio.activate_async_unavailable").to_owned());
        }
        let activate_async: unsafe extern "system" fn(
            *const u16,
            *const Guid,
            *mut PropVariant,
            *mut c_void,
            *mut *mut c_void,
        ) -> Hresult = unsafe { std::mem::transmute(proc) };

        let mut params = MrAudioActivationParams {
            activation_type: 1,
            process_loopback_params: MrProcessLoopbackParams {
                target_process_id: unsafe { win::GetCurrentProcessId() },
                process_loopback_mode: 0,
            },
        };
        let mut pv = PropVariant {
            vt: win::VT_BLOB,
            r1: 0,
            r2: 0,
            r3: 0,
            blob_cb_size: size_of::<MrAudioActivationParams>() as u32,
            blob_data: (&mut params as *mut MrAudioActivationParams).cast::<u8>(),
        };

        let handler_ptr = create_activate_handler();
        if unsafe { (*handler_ptr).event.is_null() } {
            unsafe { release_handler(handler_ptr) };
            return Err(tr("audio.create_event_failed").to_owned());
        }
        let mut operation: *mut c_void = ptr::null_mut();
        let path = cstring_wide("VAD\\Process_Loopback");
        let hr = unsafe {
            activate_async(
                path.as_ptr(),
                &win::IID_IAUDIO_CLIENT,
                &mut pv,
                handler_ptr.cast::<c_void>(),
                &mut operation,
            )
        };
        if win::failed(hr) {
            unsafe {
                if !operation.is_null() {
                    win::com_release(operation);
                }
            }
            unsafe { release_handler(handler_ptr) };
            return Err(trf("audio.activate_async_failed", &win::hex_hr(hr)));
        }
        let event = unsafe { (*handler_ptr).event };
        let waited = unsafe { win::WaitForSingleObject(event, 4000) };
        if waited != win::WAIT_OBJECT_0 {
            unsafe {
                if !operation.is_null() {
                    win::com_release(operation);
                }
            }
            unsafe { release_handler(handler_ptr) };
            return Err(tr("audio.process_loopback_timeout").to_owned());
        }
        let result = unsafe { (*handler_ptr).result.load(Ordering::SeqCst) };
        let client = unsafe { (*handler_ptr).client.load(Ordering::SeqCst) };
        if win::failed(result) || client.is_null() {
            unsafe {
                if !operation.is_null() {
                    win::com_release(operation);
                }
            }
            unsafe { release_handler(handler_ptr) };
            return Err(trf("audio.process_loopback_rejected", &win::hex_hr(result)));
        }
        unsafe {
            win::com_add_ref(client);
            if !operation.is_null() {
                win::com_release(operation);
            }
        }
        unsafe { release_handler(handler_ptr) };

        let wfx = WaveFormatEx {
            w_format_tag: win::WAVE_FORMAT_PCM,
            n_channels: 2,
            n_samples_per_sec: 48_000,
            n_avg_bytes_per_sec: 48_000 * 4,
            n_block_align: 4,
            w_bits_per_sample: 16,
            cb_size: 0,
        };
        let flags = win::AUDCLNT_STREAMFLAGS_LOOPBACK
            | win::AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | win::AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | win::AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        let hr = unsafe {
            client_initialize(
                client,
                win::AUDCLNT_SHAREMODE_SHARED,
                flags,
                0,
                0,
                (&wfx as *const WaveFormatEx).cast::<c_void>(),
                ptr::null(),
            )
        };
        if win::failed(hr) {
            unsafe {
                win::com_release(client);
            }
            return Err(trf("audio.process_init_failed", &win::hex_hr(hr)));
        }
        let mut capture: *mut c_void = ptr::null_mut();
        let hr =
            unsafe { client_get_service(client, &win::IID_IAUDIO_CAPTURE_CLIENT, &mut capture) };
        if win::failed(hr) || capture.is_null() {
            if !capture.is_null() {
                unsafe {
                    win::com_release(capture);
                }
            }
            unsafe {
                win::com_release(client);
            }
            return Err(trf("audio.get_capture_client_failed", &win::hex_hr(hr)));
        }
        let ev = unsafe { win::CreateEventW(ptr::null_mut(), 0, 0, ptr::null()) };
        if ev.is_null() || win::failed(unsafe { client_set_event_handle(client, ev) }) {
            unsafe {
                if !ev.is_null() {
                    win::CloseHandle(ev);
                }
                win::com_release(capture);
                win::com_release(client);
            }
            return Err(tr("audio.set_event_failed").to_owned());
        }
        let hr = unsafe { client_start(client) };
        if win::failed(hr) {
            unsafe {
                win::CloseHandle(ev);
                win::com_release(capture);
                win::com_release(client);
            }
            return Err(trf("audio.process_start_failed", &win::hex_hr(hr)));
        }

        *lock_mutex(&self.win_resources) = Some(WinResources {
            event: ev,
            client,
            capture,
            block_align: wfx.n_block_align as u64,
        });
        let format = AudioFormat {
            raw: unsafe {
                slice::from_raw_parts(
                    (&wfx as *const WaveFormatEx).cast::<u8>(),
                    size_of::<WaveFormatEx>(),
                )
                .to_vec()
            },
        };
        Ok(AudioStart {
            format,
            desc: tr("audio.desc_process_loopback").to_owned(),
            only_game: true,
        })
    }

    fn start_device_loopback(&self) -> Result<AudioStart, String> {
        let mut enumerator: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            win::CoCreateInstance(
                &win::CLSID_MMDEVICE_ENUMERATOR,
                ptr::null_mut(),
                win::CLSCTX_ALL,
                &win::IID_IMMDEVICE_ENUMERATOR,
                &mut enumerator,
            )
        };
        if win::failed(hr) || enumerator.is_null() {
            return Err(trf("audio.mmdevice_enumerator_failed", &win::hex_hr(hr)));
        }
        let mut device: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            enumerator_get_default_endpoint(enumerator, win::E_RENDER, win::E_CONSOLE, &mut device)
        };
        if win::failed(hr) || device.is_null() {
            unsafe {
                win::com_release(enumerator);
            }
            return Err(trf("audio.default_endpoint_failed", &win::hex_hr(hr)));
        }
        let mut client: *mut c_void = ptr::null_mut();
        let hr = unsafe {
            device_activate(
                device,
                &win::IID_IAUDIO_CLIENT,
                win::CLSCTX_ALL,
                ptr::null_mut(),
                &mut client,
            )
        };
        if win::failed(hr) || client.is_null() {
            unsafe {
                win::com_release(device);
                win::com_release(enumerator);
            }
            return Err(trf("audio.device_activate_failed", &win::hex_hr(hr)));
        }
        let mut mix: *mut WaveFormatEx = ptr::null_mut();
        let hr = unsafe { client_get_mix_format(client, &mut mix) };
        if win::failed(hr) || mix.is_null() {
            unsafe {
                win::com_release(client);
                win::com_release(device);
                win::com_release(enumerator);
            }
            return Err(trf("audio.mix_format_failed", &win::hex_hr(hr)));
        }
        let format = AudioFormat::from_wfx_ptr(mix, 0);
        unsafe {
            win::CoTaskMemFree(mix.cast::<c_void>());
        }
        let flags = win::AUDCLNT_STREAMFLAGS_LOOPBACK | win::AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
        let hr = unsafe {
            client_initialize(
                client,
                win::AUDCLNT_SHAREMODE_SHARED,
                flags,
                2_000_000,
                0,
                format.raw.as_ptr().cast::<c_void>(),
                ptr::null(),
            )
        };
        if win::failed(hr) {
            unsafe {
                win::com_release(client);
                win::com_release(device);
                win::com_release(enumerator);
            }
            return Err(trf("audio.device_init_failed", &win::hex_hr(hr)));
        }
        let mut capture: *mut c_void = ptr::null_mut();
        let hr =
            unsafe { client_get_service(client, &win::IID_IAUDIO_CAPTURE_CLIENT, &mut capture) };
        if win::failed(hr) || capture.is_null() {
            if !capture.is_null() {
                unsafe {
                    win::com_release(capture);
                }
            }
            unsafe {
                win::com_release(client);
                win::com_release(device);
                win::com_release(enumerator);
            }
            return Err(trf("audio.get_capture_client_failed", &win::hex_hr(hr)));
        }
        let ev = unsafe { win::CreateEventW(ptr::null_mut(), 0, 0, ptr::null()) };
        if ev.is_null() || win::failed(unsafe { client_set_event_handle(client, ev) }) {
            unsafe {
                if !ev.is_null() {
                    win::CloseHandle(ev);
                }
                win::com_release(capture);
                win::com_release(client);
                win::com_release(device);
                win::com_release(enumerator);
            }
            return Err(tr("audio.set_event_failed").to_owned());
        }
        let hr = unsafe { client_start(client) };
        if win::failed(hr) {
            unsafe {
                win::CloseHandle(ev);
                win::com_release(capture);
                win::com_release(client);
                win::com_release(device);
                win::com_release(enumerator);
            }
            return Err(trf("audio.device_start_failed", &win::hex_hr(hr)));
        }
        unsafe {
            win::com_release(device);
            win::com_release(enumerator);
        }
        *lock_mutex(&self.win_resources) = Some(WinResources {
            event: ev,
            client,
            capture,
            block_align: format.block_align() as u64,
        });
        Ok(AudioStart {
            format,
            desc: tr("audio.desc_system").to_owned(),
            only_game: false,
        })
    }

    pub fn stop(&self) {
        let has_sink = lock_mutex(&self.sink).is_some();
        let has_thread = lock_mutex(&self.capture_thread).is_some();
        let has_resources = lock_mutex(&self.win_resources).is_some();
        let was_active = self.active.swap(false, Ordering::SeqCst);
        if !was_active && !has_sink && !has_thread && !has_resources {
            return;
        }
        let wine_capture = self.wine_capture.swap(false, Ordering::SeqCst);
        if !wine_capture {
            self.running.store(false, Ordering::SeqCst);
            if let Some(res) = lock_mutex(&self.win_resources).as_ref() {
                if !res.event.is_null() {
                    unsafe {
                        win::SetEvent(res.event);
                    }
                }
            }
            let thread = lock_mutex(&self.capture_thread).take();
            if let Some(thread) = thread {
                // Match WaitForSingleObject(captureThread_, 3000) + CloseHandle.
                match thread.done.recv_timeout(Duration::from_secs(3)) {
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                        let _ = thread.handle.join();
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
            let resources = lock_mutex(&self.win_resources).take();
            if let Some(res) = resources {
                unsafe {
                    if !res.client.is_null() {
                        client_stop(res.client);
                    }
                    if !res.client.is_null() {
                        win::com_release(res.client);
                    }
                    if !res.capture.is_null() {
                        win::com_release(res.capture);
                    }
                    if !res.event.is_null() {
                        win::CloseHandle(res.event);
                    }
                }
            }
        }
        *lock_mutex(&self.sink) = None;
        log_info("audio: capture stopped");
    }

    pub fn shutdown(&self) {
        self.stop();
        restore_wine_hook();
    }

    fn push_audio(&self, data: Option<&[u8]>, bytes: usize, qpc: i64) {
        if !self.active.load(Ordering::SeqCst) || bytes == 0 {
            return;
        }
        let sink = lock_mutex(&self.sink);
        if self.active.load(Ordering::SeqCst) {
            if let Some(sink) = sink.as_ref() {
                sink.on_audio_data(data, bytes, qpc);
            }
        }
    }
}

fn capture_thread_proc(
    this: &'static AudioCapture,
    event: SendPtr,
    capture: SendPtr,
    block_align: u64,
) {
    let com_hr = unsafe { win::CoInitializeEx(ptr::null_mut(), win::COINIT_MULTITHREADED) };
    this.capture_loop(event.0, capture.0, block_align);
    if win::succeeded(com_hr) {
        unsafe {
            win::CoUninitialize();
        }
    }
}

impl AudioCapture {
    fn capture_loop(&'static self, event: *mut c_void, capture: *mut c_void, block_align: u64) {
        while self.running.load(Ordering::SeqCst) {
            let wait = unsafe { win::WaitForSingleObject(event, 100) };
            if !self.running.load(Ordering::SeqCst) {
                break;
            }
            if wait != win::WAIT_OBJECT_0 && wait != win::WAIT_TIMEOUT {
                break;
            }
            while self.running.load(Ordering::SeqCst) && !capture.is_null() {
                let mut data: *mut u8 = ptr::null_mut();
                let mut frames: u32 = 0;
                let mut flags: u32 = 0;
                let hr = unsafe {
                    capture_get_buffer(
                        capture,
                        &mut data,
                        &mut frames,
                        &mut flags,
                        ptr::null_mut(),
                        ptr::null_mut(),
                    )
                };
                if hr == win::AUDCLNT_S_BUFFER_EMPTY {
                    break;
                }
                if win::failed(hr) {
                    if hr == win::AUDCLNT_E_DEVICE_INVALIDATED {
                        log_warn("audio: device invalidated during capture");
                    }
                    break;
                }
                let bytes = frames as usize * block_align as usize;
                if frames > 0 {
                    if (flags & win::AUDCLNT_BUFFERFLAGS_SILENT) != 0 || data.is_null() {
                        self.push_audio(None, bytes, win::qpc_now());
                    } else {
                        let slice = unsafe { slice::from_raw_parts(data, bytes) };
                        self.push_audio(Some(slice), bytes, win::qpc_now());
                    }
                    unsafe {
                        capture_release_buffer(capture, frames);
                    }
                } else {
                    break;
                }
            }
        }
    }
}

fn cstring_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[repr(C)]
struct MrProcessLoopbackParams {
    target_process_id: u32,
    process_loopback_mode: i32,
}

#[repr(C)]
struct MrAudioActivationParams {
    activation_type: i32,
    process_loopback_params: MrProcessLoopbackParams,
}

#[repr(C)]
struct PropVariant {
    vt: u16,
    r1: u16,
    r2: u16,
    r3: u16,
    blob_cb_size: u32,
    blob_data: *mut u8,
}

#[repr(C)]
struct ActivateHandlerVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> Hresult,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    activate_completed: unsafe extern "system" fn(*mut c_void, *mut c_void) -> Hresult,
}

#[repr(C)]
struct ActivateHandler {
    vtable: *const ActivateHandlerVtbl,
    ref_count: AtomicI32,
    event: Handle,
    result: AtomicI32,
    client: AtomicPtr<c_void>,
}

static ACTIVATE_HANDLER_VTABLE: ActivateHandlerVtbl = ActivateHandlerVtbl {
    query_interface: handler_query_interface,
    add_ref: handler_add_ref,
    release: handler_release,
    activate_completed: handler_activate_completed,
};

unsafe extern "system" fn handler_query_interface(
    this: *mut c_void,
    riid: *const Guid,
    ppv: *mut *mut c_void,
) -> Hresult {
    if ppv.is_null() {
        return win::E_POINTER;
    }
    unsafe {
        if riid.is_null() {
            *ppv = ptr::null_mut();
            return win::E_NOINTERFACE;
        }
        let iid = ptr::read_unaligned(riid);
        if iid == win::IID_IUNKNOWN || iid == win::IID_IACTIVATE_AUDIO_INTERFACE_COMPLETION_HANDLER
        {
            *ppv = this;
            handler_add_ref(this);
            return win::S_OK;
        }
        *ppv = ptr::null_mut();
        win::E_NOINTERFACE
    }
}

unsafe extern "system" fn handler_add_ref(this: *mut c_void) -> u32 {
    let handler = unsafe { &*(this as *const ActivateHandler) };
    handler.ref_count.fetch_add(1, Ordering::SeqCst) as u32 + 1
}

unsafe extern "system" fn handler_release(this: *mut c_void) -> u32 {
    let handler = unsafe { &*(this as *const ActivateHandler) };
    let value = handler.ref_count.fetch_sub(1, Ordering::SeqCst) - 1;
    if value == 0 {
        unsafe {
            release_handler_owned(this);
        }
    }
    value as u32
}

unsafe fn release_handler_owned(this: *mut c_void) {
    let handler = unsafe { Box::from_raw(this as *mut ActivateHandler) };
    let client = handler.client.load(Ordering::SeqCst);
    if !client.is_null() {
        unsafe {
            win::com_release(client);
        }
    }
    if !handler.event.is_null() {
        unsafe {
            win::CloseHandle(handler.event);
        }
    }
}

fn create_activate_handler() -> *mut ActivateHandler {
    let event = unsafe { win::CreateEventW(ptr::null_mut(), 1, 0, ptr::null()) };
    Box::into_raw(Box::new(ActivateHandler {
        vtable: &ACTIVATE_HANDLER_VTABLE,
        ref_count: AtomicI32::new(1),
        event,
        result: AtomicI32::new(win::E_PENDING),
        client: AtomicPtr::new(ptr::null_mut()),
    }))
}

unsafe fn release_handler(handler: *mut ActivateHandler) {
    let handler_ref = unsafe { &*handler };
    let count = handler_ref.ref_count.fetch_sub(1, Ordering::SeqCst) - 1;
    if count == 0 {
        unsafe {
            release_handler_owned(handler.cast::<c_void>());
        }
    }
}

unsafe extern "system" fn handler_activate_completed(
    this: *mut c_void,
    operation: *mut c_void,
) -> Hresult {
    let handler = unsafe { &*(this as *const ActivateHandler) };
    let mut activate_hr: Hresult = win::E_UNEXPECTED;
    let mut unknown: *mut c_void = ptr::null_mut();
    let mut hr: Hresult = win::E_POINTER;
    if !operation.is_null() {
        let slot = unsafe { win::vtable_slot(operation, 3) };
        if !slot.is_null() {
            let get_result: unsafe extern "system" fn(
                *mut c_void,
                *mut Hresult,
                *mut *mut c_void,
            ) -> Hresult = unsafe { std::mem::transmute(slot) };
            hr = unsafe { get_result(operation, &mut activate_hr, &mut unknown) };
        }
    }
    if win::succeeded(hr) && win::succeeded(activate_hr) && !unknown.is_null() {
        let mut audio_client: *mut c_void = ptr::null_mut();
        let qhr = unsafe {
            win::com_query_interface(unknown, &win::IID_IAUDIO_CLIENT, &mut audio_client)
        };
        if win::succeeded(qhr) && !audio_client.is_null() {
            handler.client.store(audio_client, Ordering::SeqCst);
            handler.result.store(win::S_OK, Ordering::SeqCst);
        } else {
            if !audio_client.is_null() {
                unsafe {
                    win::com_release(audio_client);
                }
            }
            handler.result.store(win::E_NOINTERFACE, Ordering::SeqCst);
        }
    } else {
        let result = if win::failed(activate_hr) {
            activate_hr
        } else {
            hr
        };
        handler.result.store(result, Ordering::SeqCst);
    }
    if !unknown.is_null() {
        unsafe {
            win::com_release(unknown);
        }
    }
    if !handler.event.is_null() {
        unsafe {
            win::SetEvent(handler.event);
        }
    }
    win::S_OK
}

// Audio COM helper wrappers using verified vtable slots.
unsafe fn client_initialize(
    client: *mut c_void,
    share_mode: i32,
    flags: u32,
    buffer_duration: i64,
    periodicity: i64,
    format: *const c_void,
    session_guid: *const Guid,
) -> Hresult {
    let slot = unsafe { win::vtable_slot(client, 3) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let f: unsafe extern "system" fn(
        *mut c_void,
        i32,
        u32,
        i64,
        i64,
        *const c_void,
        *const Guid,
    ) -> Hresult = unsafe { std::mem::transmute(slot) };
    unsafe {
        f(
            client,
            share_mode,
            flags,
            buffer_duration,
            periodicity,
            format,
            session_guid,
        )
    }
}

unsafe fn client_get_mix_format(client: *mut c_void, out: *mut *mut WaveFormatEx) -> Hresult {
    let slot = unsafe { win::vtable_slot(client, 8) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let f: unsafe extern "system" fn(*mut c_void, *mut *mut WaveFormatEx) -> Hresult =
        unsafe { std::mem::transmute(slot) };
    unsafe { f(client, out) }
}

unsafe fn client_start(client: *mut c_void) -> Hresult {
    let slot = unsafe { win::vtable_slot(client, 10) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let f: unsafe extern "system" fn(*mut c_void) -> Hresult = unsafe { std::mem::transmute(slot) };
    unsafe { f(client) }
}

unsafe fn client_stop(client: *mut c_void) {
    let slot = unsafe { win::vtable_slot(client, 11) };
    if !slot.is_null() {
        let f: unsafe extern "system" fn(*mut c_void) -> Hresult =
            unsafe { std::mem::transmute(slot) };
        unsafe {
            f(client);
        }
    }
}

unsafe fn client_set_event_handle(client: *mut c_void, event: Handle) -> Hresult {
    let slot = unsafe { win::vtable_slot(client, 13) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let f: unsafe extern "system" fn(*mut c_void, Handle) -> Hresult =
        unsafe { std::mem::transmute(slot) };
    unsafe { f(client, event) }
}

unsafe fn client_get_service(client: *mut c_void, iid: &Guid, out: *mut *mut c_void) -> Hresult {
    let slot = unsafe { win::vtable_slot(client, 14) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let f: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> Hresult =
        unsafe { std::mem::transmute(slot) };
    unsafe { f(client, iid, out) }
}

unsafe fn capture_get_buffer(
    capture: *mut c_void,
    data: *mut *mut u8,
    frames: *mut u32,
    flags: *mut u32,
    device_position: *mut u64,
    qpc_position: *mut u64,
) -> Hresult {
    let slot = unsafe { win::vtable_slot(capture, 3) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let f: unsafe extern "system" fn(
        *mut c_void,
        *mut *mut u8,
        *mut u32,
        *mut u32,
        *mut u64,
        *mut u64,
    ) -> Hresult = unsafe { std::mem::transmute(slot) };
    unsafe { f(capture, data, frames, flags, device_position, qpc_position) }
}

unsafe fn capture_release_buffer(capture: *mut c_void, frames: u32) {
    let slot = unsafe { win::vtable_slot(capture, 4) };
    if !slot.is_null() {
        let f: unsafe extern "system" fn(*mut c_void, u32) -> Hresult =
            unsafe { std::mem::transmute(slot) };
        unsafe {
            f(capture, frames);
        }
    }
}

unsafe fn enumerator_get_default_endpoint(
    enumerator: *mut c_void,
    data_flow: i32,
    role: i32,
    out: *mut *mut c_void,
) -> Hresult {
    let slot = unsafe { win::vtable_slot(enumerator, 4) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let f: unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> Hresult =
        unsafe { std::mem::transmute(slot) };
    unsafe { f(enumerator, data_flow, role, out) }
}

unsafe fn device_activate(
    device: *mut c_void,
    iid: &Guid,
    cls_ctx: u32,
    params: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    let slot = unsafe { win::vtable_slot(device, 3) };
    if slot.is_null() {
        return win::E_FAIL;
    }
    let f: unsafe extern "system" fn(
        *mut c_void,
        *const Guid,
        u32,
        *mut c_void,
        *mut *mut c_void,
    ) -> Hresult = unsafe { std::mem::transmute(slot) };
    unsafe { f(device, iid, cls_ctx, params, out) }
}

// Wine mmdevapi hook state.

struct WineHookState {
    installed: bool,
    vtable: *mut *mut c_void,
    original_get_buffer: *mut c_void,
    original_release_buffer: *mut c_void,
    mix_format: AudioFormat,
    block_align: u32,
    sample_rate: u32,
}

unsafe impl Send for WineHookState {}

impl WineHookState {
    fn new() -> Self {
        Self {
            installed: false,
            vtable: ptr::null_mut(),
            original_get_buffer: ptr::null_mut(),
            original_release_buffer: ptr::null_mut(),
            mix_format: AudioFormat::default(),
            block_align: 0,
            sample_rate: 0,
        }
    }
}

static WINE_HOOK: OnceLock<Mutex<WineHookState>> = OnceLock::new();

fn wine_hook() -> &'static Mutex<WineHookState> {
    WINE_HOOK.get_or_init(|| Mutex::new(WineHookState::new()))
}

#[derive(Clone, Copy)]
struct PendingRenderBuffer {
    client: *mut c_void,
    data: *mut u8,
    frames: u32,
}

impl Default for PendingRenderBuffer {
    fn default() -> Self {
        Self {
            client: ptr::null_mut(),
            data: ptr::null_mut(),
            frames: 0,
        }
    }
}

unsafe impl Send for PendingRenderBuffer {}

static PENDING_BUFFERS: OnceLock<Mutex<[PendingRenderBuffer; 8]>> = OnceLock::new();

fn pending_buffers() -> &'static Mutex<[PendingRenderBuffer; 8]> {
    PENDING_BUFFERS
        .get_or_init(|| Mutex::new(std::array::from_fn(|_| PendingRenderBuffer::default())))
}

unsafe extern "system" fn wine_get_buffer_hook(
    this: *mut c_void,
    frames: u32,
    data: *mut *mut u8,
) -> Hresult {
    let original = lock_mutex(wine_hook()).original_get_buffer;
    if original.is_null() {
        return win::E_FAIL;
    }
    let original: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u8) -> Hresult =
        unsafe { std::mem::transmute(original) };
    let hr = unsafe { original(this, frames, data) };
    if win::succeeded(hr) && !data.is_null() {
        let buffer_data = unsafe { *data };
        let mut pending = lock_mutex(pending_buffers());
        let mut slot: isize = -1;
        let mut empty: isize = -1;
        for (index, item) in pending.iter().enumerate() {
            if item.client == this {
                slot = index as isize;
                break;
            }
            if empty < 0 && item.client.is_null() {
                empty = index as isize;
            }
        }
        if slot < 0 {
            slot = if empty >= 0 { empty } else { 0 };
        }
        let item = &mut pending[slot as usize];
        item.client = this;
        item.data = buffer_data;
        item.frames = frames;
    }
    hr
}

unsafe extern "system" fn wine_release_buffer_hook(
    this: *mut c_void,
    frames: u32,
    flags: u32,
) -> Hresult {
    let (original, block_align, sample_rate) = {
        let hook = lock_mutex(wine_hook());
        (
            hook.original_release_buffer,
            hook.block_align,
            hook.sample_rate,
        )
    };
    let mut data: *mut u8 = ptr::null_mut();
    let mut max_frames: u32 = 0;
    {
        let pending = lock_mutex(pending_buffers());
        for item in pending.iter() {
            if item.client == this {
                data = item.data;
                max_frames = item.frames;
                break;
            }
        }
    }
    if frames > 0 && block_align > 0 {
        let count = if max_frames > 0 && frames > max_frames {
            max_frames
        } else {
            frames
        };
        let bytes = count as usize * block_align as usize;
        if bytes > 0 {
            let mut qpc = win::qpc_now();
            if sample_rate > 0 {
                let mut freq = 0i64;
                unsafe {
                    win::QueryPerformanceFrequency(&mut freq);
                }
                if freq > 0 {
                    let ticks = (count as f64 * freq as f64 / sample_rate as f64) as i64;
                    qpc -= ticks;
                }
            }
            if (flags & win::AUDCLNT_BUFFERFLAGS_SILENT) != 0 || data.is_null() {
                instance().push_audio(None, bytes, qpc);
            } else {
                let slice = unsafe { slice::from_raw_parts(data, bytes) };
                instance().push_audio(Some(slice), bytes, qpc);
            }
        }
    }
    if original.is_null() {
        return win::E_FAIL;
    }
    let original: unsafe extern "system" fn(*mut c_void, u32, u32) -> Hresult =
        unsafe { std::mem::transmute(original) };
    unsafe { original(this, frames, flags) }
}

fn ensure_wine_hook() -> Result<(), String> {
    if lock_mutex(wine_hook()).installed {
        return Ok(());
    }
    if !win::init_com_for_thread() {
        return Err(tr("audio.coinit_failed").to_owned());
    }
    let mut enumerator: *mut c_void = ptr::null_mut();
    let hr = unsafe {
        win::CoCreateInstance(
            &win::CLSID_MMDEVICE_ENUMERATOR,
            ptr::null_mut(),
            win::CLSCTX_ALL,
            &win::IID_IMMDEVICE_ENUMERATOR,
            &mut enumerator,
        )
    };
    if win::failed(hr) || enumerator.is_null() {
        return Err(trf("audio.mmdevice_enumerator_failed", &win::hex_hr(hr)));
    }
    let mut device: *mut c_void = ptr::null_mut();
    let hr = unsafe {
        enumerator_get_default_endpoint(enumerator, win::E_RENDER, win::E_CONSOLE, &mut device)
    };
    if win::failed(hr) || device.is_null() {
        unsafe {
            win::com_release(enumerator);
        }
        return Err(trf("audio.default_endpoint_failed", &win::hex_hr(hr)));
    }
    let mut client: *mut c_void = ptr::null_mut();
    let hr = unsafe {
        device_activate(
            device,
            &win::IID_IAUDIO_CLIENT,
            win::CLSCTX_ALL,
            ptr::null_mut(),
            &mut client,
        )
    };
    if win::failed(hr) || client.is_null() {
        unsafe {
            win::com_release(device);
            win::com_release(enumerator);
        }
        return Err(trf("audio.device_activate_failed", &win::hex_hr(hr)));
    }
    let mut mix: *mut WaveFormatEx = ptr::null_mut();
    let hr = unsafe { client_get_mix_format(client, &mut mix) };
    if win::failed(hr) || mix.is_null() {
        unsafe {
            win::com_release(client);
            win::com_release(device);
            win::com_release(enumerator);
        }
        return Err(trf("audio.mix_format_failed", &win::hex_hr(hr)));
    }
    let format = AudioFormat::from_wfx_ptr(mix, 0);
    unsafe {
        win::CoTaskMemFree(mix.cast::<c_void>());
    }
    let hr = unsafe {
        client_initialize(
            client,
            win::AUDCLNT_SHAREMODE_SHARED,
            0,
            100_000,
            0,
            format.raw.as_ptr().cast::<c_void>(),
            ptr::null(),
        )
    };
    if win::failed(hr) {
        unsafe {
            win::com_release(client);
            win::com_release(device);
            win::com_release(enumerator);
        }
        return Err(trf("audio.init_helper_failed", &win::hex_hr(hr)));
    }
    let mut render: *mut c_void = ptr::null_mut();
    let hr = unsafe { client_get_service(client, &win::IID_IAUDIO_RENDER_CLIENT, &mut render) };
    if win::failed(hr) || render.is_null() {
        if !render.is_null() {
            unsafe {
                win::com_release(render);
            }
        }
        unsafe {
            win::com_release(client);
            win::com_release(device);
            win::com_release(enumerator);
        }
        return Err(trf("audio.get_render_client_failed", &win::hex_hr(hr)));
    }
    let vtable = unsafe { *(render as *mut *mut *mut c_void) };
    if vtable.is_null() {
        unsafe {
            win::com_release(render);
            win::com_release(client);
            win::com_release(device);
            win::com_release(enumerator);
        }
        return Err(tr("audio.vtable_protect_failed").to_owned());
    }
    let original_get = unsafe { *vtable.add(3) };
    let original_release = unsafe { *vtable.add(4) };

    {
        let mut hook = lock_mutex(wine_hook());
        hook.vtable = vtable;
        hook.original_get_buffer = original_get;
        hook.original_release_buffer = original_release;
        hook.mix_format = format.clone();
        hook.block_align = format.block_align() as u32;
        hook.sample_rate = format.sample_rate();
    }

    let pointer_size = size_of::<*mut c_void>();
    let start = vtable as usize + 3 * pointer_size;
    let page_start = start & !0xFFFusize;
    let protect_size = (start + pointer_size * 2) - page_start;
    let mut old_protect: u32 = 0;
    let protected = unsafe {
        win::VirtualProtect(
            page_start as *mut c_void,
            protect_size,
            win::PAGE_EXECUTE_READWRITE,
            &mut old_protect,
        )
    };
    if protected == 0 {
        unsafe {
            win::com_release(render);
            win::com_release(client);
            win::com_release(device);
            win::com_release(enumerator);
        }
        return Err(tr("audio.vtable_protect_failed").to_owned());
    }
    unsafe {
        *vtable.add(3) = wine_get_buffer_hook as *const () as *mut c_void;
        *vtable.add(4) = wine_release_buffer_hook as *const () as *mut c_void;
    }
    let mut ignored: u32 = 0;
    unsafe {
        win::VirtualProtect(
            page_start as *mut c_void,
            protect_size,
            old_protect,
            &mut ignored,
        );
    }

    unsafe {
        win::com_release(render);
        win::com_release(client);
        win::com_release(device);
        win::com_release(enumerator);
    }

    {
        let mut pending = lock_mutex(pending_buffers());
        for item in pending.iter_mut() {
            *item = PendingRenderBuffer::default();
        }
    }
    lock_mutex(wine_hook()).installed = true;
    Ok(())
}

fn restore_wine_hook() {
    let (vtable, original_get, original_release) = {
        let mut hook = lock_mutex(wine_hook());
        if !hook.installed {
            return;
        }
        hook.installed = false;
        let vtable = hook.vtable;
        if vtable.is_null() {
            return;
        }
        hook.vtable = ptr::null_mut();
        (
            vtable,
            hook.original_get_buffer,
            hook.original_release_buffer,
        )
    };
    let pointer_size = size_of::<*mut c_void>();
    let start = vtable as usize + 3 * pointer_size;
    let page_start = start & !0xFFFusize;
    let protect_size = (start + pointer_size * 2) - page_start;
    let mut old_protect: u32 = 0;
    let protected = unsafe {
        win::VirtualProtect(
            page_start as *mut c_void,
            protect_size,
            win::PAGE_EXECUTE_READWRITE,
            &mut old_protect,
        )
    };
    if protected == 0 {
        return;
    }
    unsafe {
        *vtable.add(3) = original_get;
        *vtable.add(4) = original_release;
    }
    let mut ignored: u32 = 0;
    unsafe {
        win::VirtualProtect(
            page_start as *mut c_void,
            protect_size,
            old_protect,
            &mut ignored,
        );
    }
}
