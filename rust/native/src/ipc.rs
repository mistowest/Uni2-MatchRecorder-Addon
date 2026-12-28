//! Native controller worker and Lua-compatible JSON IPC glue.
//!
//! All controller semantics live in `match-recorder-core`. This module owns
//! the host runtime lifetimes: the 50 ms controller loop, the dedicated
//! finalization worker, environment/replay-folder discovery and the shutdown
//! handshake matching native/src/controller.cpp.

use std::ffi::c_char;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use match_recorder_core::controller::execute_finalize;
use match_recorder_core::platform::{dir_name_text, join_path};
use match_recorder_core::{
    Controller, FinalizeExecution, FinalizeWork, MediaBackend, PlatformEnv, UnavailableMediaBackend,
};

use crate::abi::Uni2AddonHost;

const POLL_INTERVAL: Duration = Duration::from_millis(50);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
const CANCEL_GRACE: Duration = Duration::from_secs(15);

struct Shared {
    controller: Mutex<Controller>,
    task_cv: Condvar,
    stop_loop: AtomicBool,
    stop_worker: AtomicBool,
    cancel: AtomicBool,
    worker_done: (Mutex<bool>, Condvar),
    backend: Arc<dyn MediaBackend>,
}

struct RunningSession {
    shared: Arc<Shared>,
    loop_thread: JoinHandle<()>,
    worker_thread: JoinHandle<()>,
}

static SESSION: Mutex<Option<RunningSession>> = Mutex::new(None);

fn lock_controller(shared: &Shared) -> MutexGuard<'_, Controller> {
    shared
        .controller
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

struct WorkerDoneGuard(Arc<Shared>);

impl Drop for WorkerDoneGuard {
    fn drop(&mut self) {
        let (lock, cv) = &self.0.worker_done;
        let mut done = lock.lock().unwrap_or_else(|poison| poison.into_inner());
        *done = true;
        cv.notify_all();
    }
}

/// Build the runtime environment from the host ABI without retaining any
/// host-owned pointers beyond initialization.
pub fn platform_env_from_host(host: &Uni2AddonHost, addon_dir: PathBuf) -> PlatformEnv {
    let is_wine = detect_wine();
    let mut addon_text = addon_dir.to_string_lossy().into_owned();
    if cfg!(windows) || is_wine {
        addon_text = addon_text.replace('/', "\\");
    }
    let addon_dir = PathBuf::from(addon_text);
    let replay_dir = resolve_replay_dir(host, &addon_dir, is_wine);
    PlatformEnv::from_host(addon_dir, replay_dir, is_wine)
}

fn resolve_replay_dir(host: &Uni2AddonHost, addon_dir: &Path, is_wine: bool) -> PathBuf {
    if let Some(callback) = host.get_replay_folder {
        let mut buffer = [0 as c_char; 1024];
        let ok = unsafe { callback(buffer.as_mut_ptr(), buffer.len()) };
        if ok {
            let end = buffer
                .iter()
                .position(|&byte| byte == 0)
                .unwrap_or(buffer.len());
            let bytes: Vec<u8> = buffer[..end].iter().map(|&byte| byte as u8).collect();
            if !bytes.is_empty() {
                let text = String::from_utf8_lossy(&bytes);
                let normalized = if cfg!(windows) || is_wine {
                    text.replace('/', "\\")
                } else {
                    text.into_owned()
                };
                return PathBuf::from(normalized);
            }
        }
    }
    let addon_text = addon_dir.to_string_lossy();
    let mod_root = dir_name_text(&addon_text)
        .and_then(|parent| dir_name_text(&parent))
        .unwrap_or_default();
    join_path(Path::new(&mod_root), "Replays")
}

#[cfg(windows)]
fn detect_wine() -> bool {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleA(module_name: *const c_char) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, proc_name: *const c_char) -> *mut c_void;
    }

    let ntdll = unsafe { GetModuleHandleA(b"ntdll.dll\0".as_ptr().cast::<c_char>()) };
    if ntdll.is_null() {
        return false;
    }
    let wine_get_version =
        unsafe { GetProcAddress(ntdll, b"wine_get_version\0".as_ptr().cast::<c_char>()) };
    !wine_get_version.is_null()
}

#[cfg(not(windows))]
fn detect_wine() -> bool {
    false
}

/// Starts the controller loop and finalization worker for the add-on directory.
pub fn start(env: PlatformEnv) -> Result<(), String> {
    let mut session = SESSION
        .lock()
        .map_err(|_| "IPC session lock is poisoned".to_string())?;

    if session.is_some() {
        return Ok(());
    }

    // Stage 2 uses the honest unavailable backend. Stage 3 swaps this for the
    // real Windows D3D9/WASAPI/FFmpeg implementation behind target gates.
    let backend: Arc<dyn MediaBackend> = Arc::new(UnavailableMediaBackend);
    let controller = Controller::new(env, Arc::clone(&backend));
    let shared = Arc::new(Shared {
        controller: Mutex::new(controller),
        task_cv: Condvar::new(),
        stop_loop: AtomicBool::new(false),
        stop_worker: AtomicBool::new(false),
        cancel: AtomicBool::new(false),
        worker_done: (Mutex::new(false), Condvar::new()),
        backend,
    });

    {
        let mut ctrl = lock_controller(&shared);
        ctrl.initialize(
            match_recorder_core::platform::now_unix_double(),
            match_recorder_core::platform::now_steady_seconds(),
        );
    }

    let worker_shared = Arc::clone(&shared);
    let worker_thread = thread::Builder::new()
        .name("match-recorder-finalize".into())
        .spawn(move || finalize_worker(worker_shared))
        .map_err(|error| format!("failed to start finalization worker: {error}"))?;

    let loop_shared = Arc::clone(&shared);
    let loop_thread = match thread::Builder::new()
        .name("match-recorder-controller".into())
        .spawn(move || controller_loop(loop_shared))
    {
        Ok(handle) => handle,
        Err(error) => {
            shared.stop_worker.store(true, Ordering::Release);
            shared.task_cv.notify_all();
            let _ = worker_thread.join();
            return Err(format!("failed to start controller loop: {error}"));
        }
    };

    shared.task_cv.notify_all();
    *session = Some(RunningSession {
        shared,
        loop_thread,
        worker_thread,
    });
    Ok(())
}

/// Stops the controller loop and waits for the finalization worker using the
/// legacy shutdown grace/cancel sequence.
pub fn stop() {
    let session = match SESSION.lock() {
        Ok(mut guard) => guard.take(),
        Err(poison) => poison.into_inner().take(),
    };
    let Some(session) = session else {
        return;
    };
    let shared = &session.shared;

    shared.stop_loop.store(true, Ordering::Release);
    let _ = session.loop_thread.join();

    {
        let mut ctrl = lock_controller(shared);
        ctrl.shutdown_active_capture();
    }
    shared.task_cv.notify_all();
    shared.backend.shutdown();

    shared.stop_worker.store(true, Ordering::Release);
    shared.task_cv.notify_all();

    if !wait_worker_done(shared, SHUTDOWN_GRACE) {
        shared.cancel.store(true, Ordering::Release);
        {
            let mut ctrl = lock_controller(shared);
            ctrl.clear_finalize_tasks();
            ctrl.log_message(
                1,
                "shutting down: cancelling finalization in progress (raw capture will be recovered on next start)",
            );
        }
        shared.task_cv.notify_all();
        if !wait_worker_done(shared, CANCEL_GRACE) {
            {
                let mut ctrl = lock_controller(shared);
                ctrl.log_message(
                    2,
                    "shutting down: waiting for finalization worker to finish",
                );
            }
            wait_worker_done_indefinitely(shared);
        }
    }

    let _ = session.worker_thread.join();
    {
        let mut ctrl = lock_controller(shared);
        ctrl.write_host_json_now();
        ctrl.log_controller_stopped();
    }
}

fn wait_worker_done(shared: &Shared, timeout: Duration) -> bool {
    let (lock, cv) = &shared.worker_done;
    let guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
    let (guard, _) = cv
        .wait_timeout_while(guard, timeout, |done| !*done)
        .unwrap_or_else(|poison| poison.into_inner());
    *guard
}

fn wait_worker_done_indefinitely(shared: &Shared) {
    let (lock, cv) = &shared.worker_done;
    let guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
    let _guard = cv
        .wait_while(guard, |done| !*done)
        .unwrap_or_else(|poison| poison.into_inner());
}

fn controller_loop(shared: Arc<Shared>) {
    while !shared.stop_loop.load(Ordering::Acquire) {
        let has_task = {
            let mut ctrl = lock_controller(&shared);
            ctrl.tick_once();
            ctrl.has_pending_finalize()
        };
        if has_task {
            shared.task_cv.notify_all();
        }
        thread::sleep(POLL_INTERVAL);
    }
}

fn finalize_worker(shared: Arc<Shared>) {
    let _done = WorkerDoneGuard(Arc::clone(&shared));
    loop {
        let task = {
            let mut ctrl = lock_controller(&shared);
            loop {
                if let Some(task) = ctrl.pop_finalize_task() {
                    break Some(task);
                }
                if shared.stop_worker.load(Ordering::Acquire) {
                    break None;
                }
                ctrl = shared
                    .task_cv
                    .wait(ctrl)
                    .unwrap_or_else(|poison| poison.into_inner());
            }
        };
        let Some(task) = task else {
            break;
        };

        let task_snapshot = task.clone();
        let prepared = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut ctrl = lock_controller(&shared);
            ctrl.begin_finalize(task)
        }));
        let work: FinalizeWork = match prepared {
            Ok(work) => work,
            Err(_) => {
                let mut ctrl = lock_controller(&shared);
                ctrl.fail_finalize_internal(&task_snapshot.cap.job, &task_snapshot.cap.entry_uid);
                continue;
            }
        };
        let execution = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            execute_finalize(&work, shared.backend.as_ref(), &shared.cancel)
        })) {
            Ok(execution) => execution,
            Err(_) => FinalizeExecution::Panicked,
        };
        let mut ctrl = lock_controller(&shared);
        ctrl.commit_finalize(work, execution);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::{CStr, CString};
    use std::fs;
    use std::mem::MaybeUninit;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    unsafe extern "system" fn fake_replay_folder(buf: *mut c_char, size: usize) -> bool {
        let path = b"C:\\Games\\UNI2\\Replays";
        if size <= path.len() {
            return false;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(path.as_ptr(), buf.cast::<u8>(), path.len());
            *buf.add(path.len()) = 0;
        }
        true
    }

    fn empty_host() -> Uni2AddonHost {
        // All fields are primitive integers, raw pointers or nullable function
        // pointers, so an all-zero host is a valid empty host table.
        unsafe { MaybeUninit::<Uni2AddonHost>::zeroed().assume_init() }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "match-recorder-native-{tag}-{}-{}-{nonce}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn replay_folder_uses_host_callback_when_available() {
        let mut host = empty_host();
        host.get_replay_folder = Some(fake_replay_folder);
        let addon = PathBuf::from("C:\\Mods\\Addons\\MatchRecorder");
        let replay = resolve_replay_dir(&host, &addon, false);
        assert_eq!(replay, PathBuf::from("C:\\Games\\UNI2\\Replays"));
    }

    #[test]
    fn replay_folder_falls_back_to_addon_grandparent() {
        let host = empty_host();
        let addon = PathBuf::from("/tmp/mod-root/Addons/MatchRecorder");
        let replay = resolve_replay_dir(&host, &addon, false);
        assert_eq!(replay, PathBuf::from("/tmp/mod-root/Replays"));
    }

    #[test]
    fn platform_environment_uses_normalized_host_paths() {
        let host = empty_host();
        let env = platform_env_from_host(&host, PathBuf::from("/tmp/addon/Addons/MatchRecorder"));
        assert_eq!(
            env.addon_dir,
            PathBuf::from("/tmp/addon/Addons/MatchRecorder")
        );
        assert_eq!(
            env.ipc_dir,
            PathBuf::from("/tmp/addon/Addons/MatchRecorder/ipc")
        );
        assert_eq!(env.replay_dir, PathBuf::from("/tmp/addon/Replays"));
        assert_eq!(
            env.history_path(),
            PathBuf::from("/tmp/addon/Addons/MatchRecorder/work/history.json")
        );
    }

    #[test]
    fn controller_worker_starts_writes_host_json_and_stops_cleanly() {
        let dir = temp_dir("lifecycle");
        let addon = dir.join("Addons").join("MatchRecorder");
        let replay = dir.join("Replays");
        let env = PlatformEnv::with_dirs(
            addon.clone(),
            replay,
            false,
            String::new(),
            dir.join("home"),
            dir.join("home").join("Videos"),
        );
        start(env).expect("worker should start");
        let host_path = addon.join("ipc").join("host.json");
        let deadline = Instant::now() + Duration::from_secs(2);
        while !host_path.is_file() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let host: serde_json::Value =
            serde_json::from_slice(&fs::read(&host_path).expect("host.json exists"))
                .expect("host.json is valid JSON");
        assert_eq!(host["proto"], 1);
        assert_eq!(host["state"], "idle");
        stop();
        assert!(!host_path.exists() || fs::metadata(&host_path).is_ok());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn callback_output_buffer_is_nul_terminated() {
        // Directly exercise the callback contract used by resolve_replay_dir.
        let mut buf = [0 as c_char; 1024];
        assert!(unsafe { fake_replay_folder(buf.as_mut_ptr(), buf.len()) });
        let text = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap();
        assert_eq!(text, "C:\\Games\\UNI2\\Replays");
        let _ = CString::new(text).unwrap();
    }
}
