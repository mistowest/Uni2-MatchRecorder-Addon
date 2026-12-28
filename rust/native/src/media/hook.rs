//! D3D9 Present hook and host callback registration (native/src/dllmain.cpp).
//!
//! The hook is installed lazily from the add-on frame/render callbacks via
//! `Uni2AddonHost::createHook`, using the `Present` vtable slot (index 17).
//! When the hook cannot be installed the render callback drives capture as a
//! fallback.

use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::Mutex;

use crate::abi::{HostCallbackThunk, Uni2AddonHost};
use crate::host_ptr;

use super::{log_info, log_warn, recorder, win};

const D3D_OK: i32 = 0;

struct PresentHookState {
    installed: bool,
    fail_logged: bool,
    target: usize,
    original: usize,
    last_attempt_mono: f64,
}

impl PresentHookState {
    const fn new() -> Self {
        Self {
            installed: false,
            fail_logged: false,
            target: 0,
            original: 0,
            last_attempt_mono: -100.0,
        }
    }
}

static PRESENT_HOOK: Mutex<PresentHookState> = Mutex::new(PresentHookState::new());

fn lock_state() -> std::sync::MutexGuard<'static, PresentHookState> {
    PRESENT_HOOK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

type PresentFn = unsafe extern "system" fn(
    *mut c_void,
    *const c_void,
    *const c_void,
    *mut c_void,
    *const c_void,
) -> i32;

unsafe extern "system" fn match_recorder_present(
    device: *mut c_void,
    source_rect: *const c_void,
    dest_rect: *const c_void,
    dest_window: *mut c_void,
    dirty_region: *const c_void,
) -> i32 {
    if !device.is_null() {
        let host = host_ptr();
        let game_device = if host.is_null() {
            ptr::null_mut()
        } else {
            let host = unsafe { &*host };
            match host.get_d3d9_device {
                Some(callback) => unsafe { callback() },
                None => ptr::null_mut(),
            }
        };
        if game_device.is_null() || game_device == device {
            recorder::present_capture(device);
        }
    }
    let original = lock_state().original;
    if original == 0 {
        return D3D_OK;
    }
    let original: PresentFn = unsafe { std::mem::transmute(original) };
    unsafe { original(device, source_rect, dest_rect, dest_window, dirty_region) }
}

fn try_install_present_hook() {
    if lock_state().installed {
        return;
    }
    let host = host_ptr();
    if host.is_null() {
        return;
    }
    let host = unsafe { &*host };
    let (Some(get_device), Some(create_hook)) = (host.get_d3d9_device, host.create_hook) else {
        return;
    };

    let mut state = lock_state();
    if state.installed {
        return;
    }
    let mono = win::now_steady_seconds();
    if mono - state.last_attempt_mono < 2.0 {
        return;
    }
    state.last_attempt_mono = mono;
    let device = unsafe { get_device() };
    if device.is_null() {
        return;
    }
    let vtable = unsafe { *(device as *mut *mut *mut c_void) };
    if vtable.is_null() {
        return;
    }
    let target = unsafe { *vtable.add(17) };
    if target.is_null() {
        return;
    }
    let mut original: *mut c_void = ptr::null_mut();
    let ok = unsafe {
        create_hook(
            target,
            match_recorder_present as *const () as *mut c_void,
            &mut original,
            b"MatchRecorderPresent\0".as_ptr().cast::<c_char>(),
        )
    };
    if ok && !original.is_null() {
        state.target = target as usize;
        state.original = original as usize;
        state.installed = true;
        drop(state);
        log_info(&format!(
            "Present hook installed (target={:p} original={:p})",
            target, original
        ));
    } else if !state.fail_logged {
        state.fail_logged = true;
        drop(state);
        log_warn("could not install Present hook; using render callback");
    }
}

pub(super) unsafe extern "system" fn render_callback_thunk(_user: *mut c_void) {
    try_install_present_hook();
    if !lock_state().installed {
        recorder::render_callback();
    }
}

unsafe extern "system" fn frame_callback_thunk(_user: *mut c_void) {
    // Also try installing the Present hook from the regular frame callback;
    // useful when the render callback is suppressed (e.g. streamer mode).
    try_install_present_hook();
}

unsafe extern "system" fn device_lost_thunk(_user: *mut c_void) {
    recorder::device_lost_callback();
}

unsafe extern "system" fn device_reset_thunk(_user: *mut c_void) {
    recorder::device_reset_callback();
}

pub(super) fn register_host_callbacks(host: &Uni2AddonHost) {
    if let Some(register) = host.register_frame_callback {
        unsafe {
            register(frame_callback_thunk as HostCallbackThunk, ptr::null_mut());
        }
    }
    if let Some(register) = host.register_render_callback {
        unsafe {
            register(render_callback_thunk as HostCallbackThunk, ptr::null_mut());
        }
    }
    if let Some(register) = host.register_device_callbacks {
        unsafe {
            register(
                device_lost_thunk as HostCallbackThunk,
                device_reset_thunk as HostCallbackThunk,
                ptr::null_mut(),
            );
        }
    }
}

/// Shutdown order: disable the Present hook before the controller stops.
pub(super) fn before_shutdown() {
    let host = host_ptr();
    if host.is_null() {
        return;
    }
    let host = unsafe { &*host };
    let mut state = lock_state();
    if state.installed && state.target != 0 {
        if let Some(set_hook_enabled) = host.set_hook_enabled {
            unsafe {
                set_hook_enabled(state.target as *mut c_void, false);
            }
            state.installed = false;
        }
    }
}

pub(super) fn shutdown() {}
