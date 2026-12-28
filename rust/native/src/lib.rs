//! Native Rust adapter for UNI2 Improvement Mod API v7.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod abi;
mod ipc;

use std::ffi::{c_char, CStr};
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use abi::{Uni2AddonHost, UNI2_ADDON_API_VERSION};

pub const CORE_IPC_PROTOCOL_VERSION: u32 = match_recorder_core::protocol::IPC_PROTOCOL_VERSION;

static HOST: AtomicPtr<Uni2AddonHost> = AtomicPtr::new(ptr::null_mut());
static INITIALIZED: AtomicBool = AtomicBool::new(false);

const LOG_INFO: i32 = 0;
const LOG_ERROR: i32 = 2;

unsafe fn log(host: &Uni2AddonHost, level: i32, message: &'static [u8]) {
    if let Some(callback) = host.log {
        unsafe {
            callback(level, message.as_ptr().cast::<c_char>());
        }
    }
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
    if ipc::start(env).is_err() {
        INITIALIZED.store(false, Ordering::Release);
        HOST.store(ptr::null_mut(), Ordering::Release);
        unsafe {
            log(
                host,
                LOG_ERROR,
                b"Match Recorder Rust IPC worker failed to start\0",
            );
        }
        return false;
    }

    unsafe {
        log(
            host,
            LOG_INFO,
            b"Match Recorder Rust host initialized (API v7, Lua IPC v1)\0",
        );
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

    ipc::stop();
    let host = HOST.swap(ptr::null_mut(), Ordering::AcqRel);
    if !host.is_null() {
        let host = unsafe { &*host };
        unsafe {
            log(host, LOG_INFO, b"Match Recorder Rust host shutdown\0");
        }
    }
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
