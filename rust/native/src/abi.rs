//! C-compatible declarations for UNI2 Improvement Mod add-on API v7.
//!
//! Function-pointer slots not yet invoked by the Rust adapter use an opaque
//! function type. All function pointers have the same pointer-sized ABI slot;
//! the field order and C representation mirror native/include/AddonApi.h.

use std::ffi::{c_char, c_void};

pub const UNI2_ADDON_API_VERSION: u32 = 7;

pub type OpaqueHostFn = unsafe extern "system" fn();
pub type HostLogFn = unsafe extern "system" fn(level: i32, message: *const c_char);
pub type HostGetReplayFolderFn =
    unsafe extern "system" fn(out_buf: *mut c_char, out_size: usize) -> bool;
pub type HostGetD3D9DeviceFn = unsafe extern "system" fn() -> *mut c_void;
pub type HostCallbackThunk = unsafe extern "system" fn(user: *mut c_void);
pub type HostRegisterCallbackFn =
    unsafe extern "system" fn(callback: HostCallbackThunk, user: *mut c_void);
pub type HostRegisterDeviceCallbacksFn = unsafe extern "system" fn(
    on_lost: HostCallbackThunk,
    on_reset: HostCallbackThunk,
    user: *mut c_void,
);
pub type HostCreateHookFn = unsafe extern "system" fn(
    target: *mut c_void,
    detour: *mut c_void,
    original: *mut *mut c_void,
    label: *const c_char,
) -> bool;
pub type HostSetHookEnabledFn =
    unsafe extern "system" fn(target: *mut c_void, enabled: bool) -> bool;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Uni2GameResult {
    pub ending: i32,
    pub winner: i32,
    pub local_side: i32,
    pub steam_id: [u64; 2],
    pub chara: [i32; 2],
    pub record: *const u8,
    pub record_size: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Uni2NetSessionStatus {
    pub peer_steam_id: u64,
    pub peer_state: u32,
    pub players: i32,
    pub spectators: i32,
    pub ping_ms: i32,
    pub kbps_sent: i32,
    pub pending_output: i32,
    pub local_frames_behind: i32,
    pub remote_frames_behind: i32,
    pub synchronizing: bool,
    pub is_spectator: bool,
}

#[repr(C)]
pub struct Uni2AddonHost {
    pub api_version: u32,
    pub im_version: *const c_char,
    pub game_dir: *const c_char,
    pub mod_root_dir: *const c_char,

    pub log: Option<HostLogFn>,
    pub get_d3d9_device: Option<HostGetD3D9DeviceFn>,
    pub get_game_window: Option<OpaqueHostFn>,
    pub get_imgui_context: Option<OpaqueHostFn>,

    pub rva_to_address: Option<OpaqueHostFn>,
    pub signature_address: Option<OpaqueHostFn>,
    pub read_memory: Option<OpaqueHostFn>,
    pub write_memory: Option<OpaqueHostFn>,

    pub register_frame_callback: Option<HostRegisterCallbackFn>,
    pub register_overlay_callback: Option<OpaqueHostFn>,
    pub register_hud_callback: Option<OpaqueHostFn>,
    pub register_wnd_proc_callback: Option<OpaqueHostFn>,
    pub register_device_callbacks: Option<HostRegisterDeviceCallbacksFn>,

    pub show_toast: Option<OpaqueHostFn>,
    pub notify: Option<OpaqueHostFn>,
    pub add_main_menu_button: Option<OpaqueHostFn>,

    pub register_render_callback: Option<HostRegisterCallbackFn>,
    pub register_game_events: Option<OpaqueHostFn>,
    pub set_overlay_blocks_input: Option<OpaqueHostFn>,

    pub create_hook: Option<HostCreateHookFn>,
    pub create_api_hook: Option<OpaqueHostFn>,
    pub set_hook_enabled: Option<HostSetHookEnabledFn>,

    pub get_scene: Option<OpaqueHostFn>,
    pub get_scene_frames: Option<OpaqueHostFn>,
    pub is_in_match: Option<OpaqueHostFn>,
    pub is_online: Option<OpaqueHostFn>,
    pub is_spectating: Option<OpaqueHostFn>,
    pub get_local_side: Option<OpaqueHostFn>,
    pub get_loaded_character: Option<OpaqueHostFn>,
    pub get_character_name: Option<OpaqueHostFn>,

    pub get_local_steam_id: Option<OpaqueHostFn>,
    pub set_rich_presence_note: Option<OpaqueHostFn>,
    pub get_replay_folder: Option<HostGetReplayFolderFn>,
    pub save_replay_record: Option<OpaqueHostFn>,

    pub config_get_string: Option<OpaqueHostFn>,
    pub config_get_int: Option<OpaqueHostFn>,
    pub config_set_string: Option<OpaqueHostFn>,
    pub config_set_int: Option<OpaqueHostFn>,

    pub register_net_session_provider: Option<OpaqueHostFn>,
    pub is_spectator_store_held: Option<OpaqueHostFn>,
    pub register_confirmed_input_provider: Option<OpaqueHostFn>,

    pub get_raw_scene: Option<OpaqueHostFn>,
    pub get_lobby_member_data: Option<OpaqueHostFn>,
    pub get_netplay_summary: Option<OpaqueHostFn>,

    pub set_session_builder: Option<OpaqueHostFn>,

    pub get_spectate_state: Option<OpaqueHostFn>,
    pub spectate_watch: Option<OpaqueHostFn>,
    pub spectate_leave: Option<OpaqueHostFn>,
    pub get_spectators_allowed: Option<OpaqueHostFn>,
    pub set_spectators_allowed: Option<OpaqueHostFn>,
    pub get_spectate_newest_frame: Option<OpaqueHostFn>,
    pub get_spectate_buffered_frames: Option<OpaqueHostFn>,
    pub get_spectate_upload_bytes: Option<OpaqueHostFn>,

    pub set_catch_up: Option<OpaqueHostFn>,
    pub set_present_skip: Option<OpaqueHostFn>,

    pub set_keyboard_modal: Option<OpaqueHostFn>,
    pub is_im_overlay_open: Option<OpaqueHostFn>,

    pub register_steam_callback_filter: Option<OpaqueHostFn>,

    pub draw_game_text: Option<OpaqueHostFn>,

    pub get_display_timing_info: Option<OpaqueHostFn>,
    pub set_display_phase_offset_ns: Option<OpaqueHostFn>,
    pub get_round_index: Option<OpaqueHostFn>,
}

const _: () = {
    assert!(std::mem::offset_of!(Uni2AddonHost, log) == std::mem::size_of::<usize>() * 4);
    assert!(std::mem::size_of::<Uni2AddonHost>() == std::mem::size_of::<usize>() * 66);
};
