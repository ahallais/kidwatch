//! The Windows program's media side of a call: Agora's native Windows library, through the small C++
//! layer in `native/agora_shim.cpp`, set up like the Portal's `Calls.kt`. (The web library was tried
//! first: the watch never showed its picture.) Only in a Windows build with the feature
//! `native-calls`; elsewhere the commands do nothing and joining answers that it is not there.
//! The library draws the pictures into child windows of the app's window, placed where the page says.

use serde::Deserialize;
use tauri::{AppHandle, State as TState};

use crate::AppState;

/// What the page gives: the `JoinInfo` of `call_start`, the size the watch shows, and its choices.
#[derive(Deserialize)]
pub struct NativeJoin {
    app_id: String,
    token: String,
    channel: String,
    uid: u32,
    peer_uid: u32,
    talk_type: i64,
    #[serde(default)]
    width: Option<i32>,
    #[serde(default)]
    height: Option<i32>,
    #[serde(default)]
    camera: Option<bool>,
    /// Names of the devices chosen in "Camera and sound"; empty for the default ones.
    #[serde(default)]
    cam_name: String,
    #[serde(default)]
    mic_name: String,
    #[serde(default)]
    spk_name: String,
}

#[cfg(all(windows, feature = "native-calls"))]
mod imp {
    use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
    use std::path::PathBuf;
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Mutex, OnceLock};

    use serde_json::json;
    use tauri::{AppHandle, Emitter, Manager};

    use super::NativeJoin;

    type EventCb = extern "C" fn(*const c_char, c_int);
    type LogCb = extern "C" fn(*const c_char);

    extern "C" {
        fn kw_join(
            app_id: *const c_char, token: *const c_char, channel: *const c_char, uid: c_uint, peer_uid: c_uint, video: c_int,
            camera: c_int, width: c_int, height: c_int, cam: *const c_char, mic: *const c_char,
            spk: *const c_char, sdk_log: *const c_char, on_event: EventCb, on_log: LogCb,
        ) -> c_int;
        fn kw_set_camera(on: c_int);
        fn kw_set_microphone(on: c_int);
        fn kw_devices(cam: *const c_char, mic: *const c_char, spk: *const c_char);
        fn kw_leave();
        fn kw_views_place(parent: *mut c_void, show_remote: c_int, rx: c_int, ry: c_int, rw: c_int, rh: c_int, show_local: c_int, lx: c_int, ly: c_int, lw: c_int, lh: c_int);
        fn kw_views_remove();
        fn kw_canvases();
        fn kw_set_log(on_log: LogCb);
    }

    /// Where a picture goes in the window: left, top, width, height in real pixels. None: not shown.
    pub type Place = Option<[i32; 4]>;

    pub enum Job {
        Join(Box<NativeJoin>),
        Camera(bool),
        Microphone(bool),
        Devices(String, String, String),
        Views(Place, Place),
        Leave,
    }

    /// Windows belong to the main thread: do `f` there and wait for it.
    fn on_main(f: impl FnOnce(&AppHandle) + Send + 'static) {
        let Some(app) = APP.get() else { return };
        let (tx, rx) = channel::<()>();
        let handle = app.clone();
        if app.run_on_main_thread(move || { f(&handle); let _ = tx.send(()); }).is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_secs(3));
        }
    }

    fn views(remote: Place, local: Place) {
        on_main(move |app| {
            let Some(hwnd) = app.get_webview_window("main").and_then(|w| w.hwnd().ok()) else { return };
            let (r, l) = (remote.unwrap_or_default(), local.unwrap_or_default());
            unsafe {
                kw_views_place(hwnd.0 as isize as *mut c_void, remote.is_some() as c_int, r[0], r[1], r[2], r[3], local.is_some() as c_int, l[0], l[1], l[2], l[3]);
            }
        });
        unsafe { kw_canvases() };
    }

    fn leave() {
        unsafe { kw_leave() };
        on_main(|_| unsafe { kw_views_remove() });
    }

    static APP: OnceLock<AppHandle> = OnceLock::new();
    static LOG: OnceLock<PathBuf> = OnceLock::new();
    static JOBS: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();

    fn log(line: &str) {
        if let Some(path) = LOG.get() {
            crate::calls::append_log(path, &format!("{} {line}", crate::calls::stamp()));
        }
    }

    extern "C" fn on_log(line: *const c_char) {
        if !line.is_null() {
            log(&unsafe { CStr::from_ptr(line) }.to_string_lossy());
        }
    }

    /// To the page, which hands it to `window.onKidCall` as the Android side does.
    fn emit(kind: &str, code: i32) {
        if let Some(app) = APP.get() {
            let _ = app.emit("kidcall", json!({"type": kind, "code": code}));
        }
    }

    extern "C" fn on_event(kind: *const c_char, code: c_int) {
        if !kind.is_null() {
            emit(&unsafe { CStr::from_ptr(kind) }.to_string_lossy(), code);
        }
    }

    fn join(j: NativeJoin) {
        let c = |s: &str| CString::new(s).unwrap_or_default();
        let sdk_log = LOG.get().map(|p| p.with_file_name("agora-native.log").display().to_string()).unwrap_or_default();
        let (app_id, token, channel) = (c(&j.app_id), c(&j.token), c(&j.channel));
        let (cam, mic, spk, sdk_log) = (c(&j.cam_name), c(&j.mic_name), c(&j.spk_name), c(&sdk_log));
        let video = j.talk_type != 0;
        let r = unsafe {
            kw_leave();
            kw_join(
                app_id.as_ptr(), token.as_ptr(), channel.as_ptr(), j.uid, j.peer_uid, video as c_int,
                (video && j.camera.unwrap_or(true)) as c_int, j.width.unwrap_or(240), j.height.unwrap_or(240),
                cam.as_ptr(), mic.as_ptr(), spk.as_ptr(), sdk_log.as_ptr(), on_event, on_log,
            )
        };
        if r != 0 {
            leave();
            emit("error", r);
        }
    }

    /// One thread does everything in the order asked: the library's calls block.
    pub fn send(app: &AppHandle, log_path: PathBuf, job: Job) {
        let _ = APP.set(app.clone());
        let _ = LOG.set(log_path);
        let jobs = JOBS.get_or_init(|| {
            let (tx, rx) = channel::<Job>();
            std::thread::spawn(move || {
                unsafe { kw_set_log(on_log) };
                for job in rx {
                    match job {
                        Job::Join(j) => join(*j),
                        Job::Camera(on) => unsafe { kw_set_camera(on as c_int) },
                        Job::Microphone(on) => unsafe { kw_set_microphone(on as c_int) },
                        Job::Devices(cam, mic, spk) => {
                            let c = |s: &str| CString::new(s).unwrap_or_default();
                            let (cam, mic, spk) = (c(&cam), c(&mic), c(&spk));
                            unsafe { kw_devices(cam.as_ptr(), mic.as_ptr(), spk.as_ptr()) }
                        }
                        Job::Views(remote, local) => views(remote, local),
                        Job::Leave => leave(),
                    }
                }
            });
            Mutex::new(tx)
        });
        let _ = jobs.lock().unwrap().send(job);
    }
}

#[cfg(all(windows, feature = "native-calls"))]
fn send(app: &AppHandle, st: &AppState, job: imp::Job) {
    imp::send(app, st.path.with_file_name("call.log"), job);
}

#[tauri::command]
pub fn native_call_join(app: AppHandle, st: TState<'_, AppState>, info: NativeJoin) -> Result<(), String> {
    #[cfg(all(windows, feature = "native-calls"))]
    {
        send(&app, &st, imp::Job::Join(Box::new(info)));
        Ok(())
    }
    #[cfg(not(all(windows, feature = "native-calls")))]
    {
        let _ = (app, st, info.app_id, info.token, info.channel, info.uid, info.peer_uid, info.talk_type, info.width, info.height, info.camera, info.cam_name, info.mic_name, info.spk_name);
        Err("The native call library is not in this build.".into())
    }
}

#[tauri::command]
pub fn native_call_camera(app: AppHandle, st: TState<'_, AppState>, on: bool) {
    #[cfg(all(windows, feature = "native-calls"))]
    send(&app, &st, imp::Job::Camera(on));
    #[cfg(not(all(windows, feature = "native-calls")))]
    let _ = (app, st, on);
}

#[tauri::command]
pub fn native_call_microphone(app: AppHandle, st: TState<'_, AppState>, on: bool) {
    #[cfg(all(windows, feature = "native-calls"))]
    send(&app, &st, imp::Job::Microphone(on));
    #[cfg(not(all(windows, feature = "native-calls")))]
    let _ = (app, st, on);
}

/// Move the running call to the devices now chosen in "Camera and sound" (names; empty: the default ones).
#[tauri::command]
pub fn native_call_devices(app: AppHandle, st: TState<'_, AppState>, cam: String, mic: String, spk: String) {
    #[cfg(all(windows, feature = "native-calls"))]
    send(&app, &st, imp::Job::Devices(cam, mic, spk));
    #[cfg(not(all(windows, feature = "native-calls")))]
    let _ = (app, st, cam, mic, spk);
}

/// Where the page has its boxes for the watch's picture and ours: left, top, width, height in real
/// pixels from the corner of the window's content. Absent: that picture is not shown now.
#[tauri::command]
pub fn native_call_views(app: AppHandle, st: TState<'_, AppState>, remote: Option<[i32; 4]>, local: Option<[i32; 4]>) {
    #[cfg(all(windows, feature = "native-calls"))]
    send(&app, &st, imp::Job::Views(remote, local));
    #[cfg(not(all(windows, feature = "native-calls")))]
    let _ = (app, st, remote, local);
}

#[tauri::command]
pub fn native_call_leave(app: AppHandle, st: TState<'_, AppState>) {
    #[cfg(all(windows, feature = "native-calls"))]
    send(&app, &st, imp::Job::Leave);
    #[cfg(not(all(windows, feature = "native-calls")))]
    let _ = (app, st);
}
