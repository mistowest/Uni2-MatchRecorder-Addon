//! Minimal native adapter entry points. Media capture is intentionally not
//! initialized until the ABI and lifecycle integration have dedicated tests.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod abi;

use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use abi::{Uni2AddonHost, UNI2_ADDON_API_VERSION};

pub const CORE_IPC_PROTOCOL_VERSION: u32 =
    match_recorder_core::protocol::IPC_PROTOCOL_VERSION;

static HOST: AtomicPtr<Uni2AddonHost> = AtomicPtr::new(ptr::null_mut());
static INITIALIZED: AtomicBool = AtomicBool::new(false);

const LOG_INFO: i32 = 0;

unsafe fn log(host: &Uni2AddonHost, level: i32, message: &'static [u8]) {
    if let Some(callback) = host.log {
        unsafe {
            callback(level, message.as_ptr().cast::<std::ffi::c_char>());
        }
    }
}

/// Entry point required by UNI2 Improvement Mod (API v7).
///
/// # Safety
/// The host must provide a readable API-v7 structure for the duration of the
/// call. The mod owns the structure and its callback implementations.
#[no_mangle]
pub unsafe extern "system" fn UNI2_AddonInit(
    host: *const Uni2AddonHost,
    _addon_dir: *const std::ffi::c_char,
) -> bool {
    if host.is_null() {
        return false;
    }

    let host = unsafe { &*host };
    if host.api_version != UNI2_ADDON_API_VERSION {
        return false;
    }

    if INITIALIZED.swap(true, Ordering::AcqRel) {
        return true;
    }

    HOST.store(
        host as *const Uni2AddonHost as *mut Uni2AddonHost,
        Ordering::Release,
    );
    unsafe {
        log(
            host,
            LOG_INFO,
            b"Match Recorder Rust core initialized (API v7; capture adapter pending)\0",
        );
    }
    true
}

/// Shutdown entry point required by UNI2 Improvement Mod.
///
/// # Safety
/// The host pointer is valid until the mod invokes this function during add-on
/// shutdown. The callback is not retained after this call returns.
#[no_mangle]
pub unsafe extern "system" fn UNI2_AddonShutdown() {
    if !INITIALIZED.swap(false, Ordering::AcqRel) {
        return;
    }

    let host = HOST.swap(ptr::null_mut(), Ordering::AcqRel);
    if !host.is_null() {
        let host = unsafe { &*host };
        unsafe {
            log(host, LOG_INFO, b"Match Recorder Rust core shutdown\0");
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
        assert_eq!(size_of::<Uni2AddonHost>(), pointer_size * 65);
        assert_eq!(size_of::<bool>(), 1);
    }

    #[test]
    fn api_versions_match_the_protocol_contract() {
        assert_eq!(UNI2_ADDON_API_VERSION, 7);
        assert_eq!(CORE_IPC_PROTOCOL_VERSION, 1);
    }
}
