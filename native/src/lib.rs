//! Native Rust adapter for UNI2 Improvement Mod API v7.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod abi;
mod ipc;
mod logging;
mod media;

use std::ffi::{c_char, CStr};
use std::path::PathBuf;
use std::ptr;

use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

// Rust's Windows GNU standard library references GetHostNameW, which is
// missing from some MinGW-w64 ws2_32 import libraries. Provide the compatible
// Winsock entry point using the universally available GetComputerNameW API.
#[cfg(all(windows, target_env = "gnu"))]
#[no_mangle]
pub unsafe extern "system" fn GetHostNameW(name: *mut u16, name_len: usize) -> i32 {
    if name.is_null() || name_len == 0 || name_len > u32::MAX as usize {
        return -1;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetComputerNameW(buffer: *mut u16, size: *mut u32) -> i32;
    }

    let mut size = name_len as u32;
    if unsafe { GetComputerNameW(name, &mut size) } != 0 {
        0
    } else {
        -1
    }
}


use abi::{Uni2AddonHost, UNI2_ADDON_API_VERSION};

pub const CORE_IPC_PROTOCOL_VERSION: u32 = match_recorder_core::protocol::IPC_PROTOCOL_VERSION;

static HOST: AtomicPtr<Uni2AddonHost> = AtomicPtr::new(ptr::null_mut());
static INITIALIZED: AtomicBool = AtomicBool::new(false);

pub(crate) fn host_ptr() -> *const Uni2AddonHost {
    HOST.load(Ordering::Acquire)
}

/// Entry point required by UNI2 Improvement Mod (API v7).
///
/// # Safety
/// The host and add-on directory pointers must reference valid NUL-terminated
/// data for the duration of this call. The host structure remains owned by the
/// mod and valid until the matching shutdown callback.
#[no_mangle]
pub unsafe extern "system" fn UNI2_AddonInit(
    host: *const Uni2AddonHost,
    addon_dir: *const c_char,
) -> bool {
    if host.is_null() || addon_dir.is_null() {
        return false;
    }

    let host = unsafe { &*host };
    if host.api_version < UNI2_ADDON_API_VERSION {
        return false;
    }

    if INITIALIZED.swap(true, Ordering::AcqRel) {
        return true;
    }

    let addon_dir = unsafe { CStr::from_ptr(addon_dir) };
    let addon_dir = PathBuf::from(addon_dir.to_string_lossy().into_owned());
    HOST.store(
        host as *const Uni2AddonHost as *mut Uni2AddonHost,
        Ordering::Release,
    );

    let env = ipc::platform_env_from_host(host, addon_dir);
    let _ = std::fs::create_dir_all(&env.ipc_dir);
    let _ = std::fs::create_dir_all(&env.work_dir);
    logging::init(&env.work_dir);
    logging::info(&format!(
        "MatchRecorderCore v{} init (api={}, wine={})",
        match_recorder_core::platform::NATIVE_VERSION,
        host.api_version,
        i32::from(env.is_wine)
    ));
    match_recorder_core::logging::set_log_sink(Some(logging::log));
    media::register_host_callbacks(host);
    if ipc::start(env).is_err() {
        logging::error("failed to start native controller");
        match_recorder_core::logging::set_log_sink(None);
        INITIALIZED.store(false, Ordering::Release);
        HOST.store(ptr::null_mut(), Ordering::Release);
        return false;
    }
    true
}

/// Shutdown entry point required by UNI2 Improvement Mod.
///
/// # Safety
/// The host pointer remains valid until this function returns.
#[no_mangle]
pub unsafe extern "system" fn UNI2_AddonShutdown() {
    if !INITIALIZED.swap(false, Ordering::AcqRel) {
        return;
    }

    logging::info("MatchRecorderCore shutdown");
    media::before_shutdown();
    ipc::stop();
    media::shutdown();
    match_recorder_core::logging::set_log_sink(None);
    HOST.store(ptr::null_mut(), Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, offset_of, size_of};

    #[test]
    fn host_structure_matches_the_abi_v7_pointer_layout() {
        let pointer_size = size_of::<usize>();
        assert!(align_of::<Uni2AddonHost>() >= align_of::<u32>());
        assert_eq!(offset_of!(Uni2AddonHost, log), pointer_size * 4);
        assert_eq!(size_of::<Uni2AddonHost>(), pointer_size * 66);
        assert_eq!(size_of::<bool>(), 1);
    }

    #[test]
    fn api_versions_match_the_protocol_contract() {
        assert_eq!(UNI2_ADDON_API_VERSION, 7);
        assert_eq!(CORE_IPC_PROTOCOL_VERSION, 1);
    }
}
