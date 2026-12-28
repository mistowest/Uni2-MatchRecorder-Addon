//! Minimal Win32 bindings shared by the native media implementation.
//!
//! Only the functions and constants used by the legacy D3D9/WASAPI paths are
//! declared here. COM methods are invoked through vtable slots so the add-on
//! does not need to link against d3d9 or mmdevapi import libraries.

#![allow(dead_code)]

use std::ffi::{c_char, c_void};
use std::sync::OnceLock;

pub type Handle = *mut c_void;
pub type Hresult = i32;

pub const S_OK: Hresult = 0;
pub const E_FAIL: Hresult = -2_147_467_259;
pub const E_POINTER: Hresult = -2_147_467_261;
pub const E_NOINTERFACE: Hresult = -2_147_467_262;
pub const E_UNEXPECTED: Hresult = -2_147_418_113;
pub const E_PENDING: Hresult = -2_147_483_638;
pub const RPC_E_CHANGED_MODE: Hresult = -2_147_417_850;
pub const INVALID_CALL: Hresult = -2_005_530_516;

pub const CLSCTX_ALL: u32 = 23;
pub const COINIT_MULTITHREADED: u32 = 0;
pub const VT_BLOB: u16 = 65;

pub const WAIT_OBJECT_0: u32 = 0;
pub const WAIT_TIMEOUT: u32 = 258;
pub const PAGE_EXECUTE_READWRITE: u32 = 0x40;
pub const THREAD_PRIORITY_BELOW_NORMAL: i32 = -1;

pub const AUDCLNT_STREAMFLAGS_LOOPBACK: u32 = 131_072;
pub const AUDCLNT_STREAMFLAGS_EVENTCALLBACK: u32 = 262_144;
pub const AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM: u32 = 2_147_483_648;
pub const AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY: u32 = 134_217_728;
pub const AUDCLNT_SHAREMODE_SHARED: i32 = 0;
pub const AUDCLNT_BUFFERFLAGS_SILENT: u32 = 2;
pub const AUDCLNT_S_BUFFER_EMPTY: Hresult = 143_196_161;
pub const AUDCLNT_E_DEVICE_INVALIDATED: Hresult = -2_004_287_484;

pub const WAVE_FORMAT_PCM: u16 = 1;
pub const WAVE_FORMAT_EXTENSIBLE: u16 = 0xfffe;

pub const D3DFMT_UNKNOWN: u32 = 0;
pub const D3DFMT_A8R8G8B8: u32 = 21;
pub const D3DFMT_X8R8G8B8: u32 = 22;
pub const D3DPOOL_SYSTEMMEM: u32 = 2;
pub const D3DMULTISAMPLE_NONE: i32 = 0;
pub const D3DTEXF_NONE: i32 = 0;
pub const D3DTEXF_LINEAR: i32 = 2;
pub const D3DBACKBUFFER_TYPE_MONO: i32 = 0;
pub const D3DLOCK_READONLY: u32 = 16;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl Guid {
    const fn from_parts(data1: u32, data2: u16, data3: u16, tail: [u8; 8]) -> Self {
        Self {
            data1,
            data2,
            data3,
            data4: tail,
        }
    }
}

pub const IID_IUNKNOWN: Guid =
    Guid::from_parts(0x0000_0000, 0x0000, 0x0000, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
pub const IID_IAUDIO_CLIENT: Guid = Guid::from_parts(
    0x1cb9_ad4c,
    0xdbfa,
    0x4c32,
    [0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2],
);
pub const IID_IAUDIO_RENDER_CLIENT: Guid = Guid::from_parts(
    0xf294_acfc,
    0x3146,
    0x4483,
    [0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2],
);
pub const IID_IAUDIO_CAPTURE_CLIENT: Guid = Guid::from_parts(
    0xc8ad_bd64,
    0xe71e,
    0x48a0,
    [0xa4, 0xde, 0x18, 0x5c, 0x39, 0x5c, 0xd3, 0x17],
);
pub const IID_IACTIVATE_AUDIO_INTERFACE_COMPLETION_HANDLER: Guid = Guid::from_parts(
    0x41d9_49ab,
    0x9862,
    0x444a,
    [0x80, 0xf6, 0xc2, 0x61, 0x33, 0x4d, 0xa5, 0xeb],
);
pub const IID_IMMDEVICE: Guid = Guid::from_parts(
    0xd666_063f,
    0x1587,
    0x4e43,
    [0x81, 0xf1, 0xb9, 0x48, 0xe8, 0x07, 0x36, 0x3f],
);
pub const IID_IMMDEVICE_ENUMERATOR: Guid = Guid::from_parts(
    0xa956_64d2,
    0x9614,
    0x4f35,
    [0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6],
);
pub const CLSID_MMDEVICE_ENUMERATOR: Guid = Guid::from_parts(
    0xbcde_0395,
    0xe52f,
    0x467c,
    [0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e],
);

pub const E_RENDER: i32 = 0;
pub const E_CONSOLE: i32 = 0;

#[link(name = "kernel32")]
extern "system" {
    pub fn QueryPerformanceCounter(out: *mut i64) -> i32;
    pub fn QueryPerformanceFrequency(out: *mut i64) -> i32;
    pub fn GetCurrentThread() -> Handle;
    pub fn SetThreadPriority(thread: Handle, priority: i32) -> i32;
    pub fn GetModuleHandleA(name: *const c_char) -> *mut c_void;
    pub fn LoadLibraryA(name: *const c_char) -> *mut c_void;
    pub fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    pub fn GetCurrentProcessId() -> u32;
    pub fn CreateEventW(
        attrs: *mut c_void,
        manual_reset: i32,
        initial_state: i32,
        name: *const u16,
    ) -> Handle;
    pub fn SetEvent(event: Handle) -> i32;
    pub fn CloseHandle(handle: Handle) -> i32;
    pub fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    pub fn VirtualProtect(
        address: *mut c_void,
        size: usize,
        new_protect: u32,
        old_protect: *mut u32,
    ) -> i32;
}

#[link(name = "ole32")]
extern "system" {
    pub fn CoInitializeEx(reserved: *mut c_void, co_init: u32) -> Hresult;
    pub fn CoUninitialize();
    pub fn CoCreateInstance(
        clsid: *const Guid,
        outer: *mut c_void,
        class_context: u32,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> Hresult;
    pub fn CoTaskMemFree(ptr: *mut c_void);
}

pub fn succeeded(hr: Hresult) -> bool {
    hr >= 0
}

pub fn failed(hr: Hresult) -> bool {
    hr < 0
}

pub fn hex_hr(hr: Hresult) -> String {
    format!("0x{:08X}", hr as u32)
}

pub fn init_com_for_thread() -> bool {
    let hr = unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_MULTITHREADED) };
    succeeded(hr) || hr == RPC_E_CHANGED_MODE
}

pub fn qpc_frequency() -> f64 {
    static FREQ: OnceLock<f64> = OnceLock::new();
    *FREQ.get_or_init(|| {
        let mut value = 0i64;
        unsafe {
            QueryPerformanceFrequency(&mut value);
        }
        if value > 0 {
            value as f64
        } else {
            1_000_000.0
        }
    })
}

pub fn qpc_now() -> i64 {
    let mut value = 0i64;
    unsafe {
        QueryPerformanceCounter(&mut value);
    }
    value
}

pub fn qpc_delta_us(start: i64, end: i64) -> f64 {
    (end - start) as f64 * 1_000_000.0 / qpc_frequency()
}

pub fn us_to_ticks(us: f64) -> i64 {
    (us * qpc_frequency() / 1_000_000.0) as i64
}

pub fn now_steady_seconds() -> f64 {
    qpc_now() as f64 / qpc_frequency()
}

pub unsafe fn vtable_slot(object: *mut c_void, index: usize) -> *mut c_void {
    if object.is_null() {
        return std::ptr::null_mut();
    }
    let vtable = unsafe { *(object as *mut *mut *mut c_void) };
    if vtable.is_null() {
        return std::ptr::null_mut();
    }
    unsafe { *vtable.add(index) }
}

pub unsafe fn com_release(object: *mut c_void) {
    if object.is_null() {
        return;
    }
    let slot = unsafe { vtable_slot(object, 2) };
    if slot.is_null() {
        return;
    }
    let release: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { std::mem::transmute(slot) };
    unsafe {
        release(object);
    }
}

pub unsafe fn com_add_ref(object: *mut c_void) -> u32 {
    if object.is_null() {
        return 0;
    }
    let slot = unsafe { vtable_slot(object, 1) };
    if slot.is_null() {
        return 0;
    }
    let add_ref: unsafe extern "system" fn(*mut c_void) -> u32 =
        unsafe { std::mem::transmute(slot) };
    unsafe { add_ref(object) }
}

pub unsafe fn com_query_interface(
    object: *mut c_void,
    iid: *const Guid,
    out: *mut *mut c_void,
) -> Hresult {
    if object.is_null() {
        return E_POINTER;
    }
    let slot = unsafe { vtable_slot(object, 0) };
    if slot.is_null() {
        return E_FAIL;
    }
    let query: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> Hresult =
        unsafe { std::mem::transmute(slot) };
    unsafe { query(object, iid, out) }
}

pub fn path_to_ffmpeg_url(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}
