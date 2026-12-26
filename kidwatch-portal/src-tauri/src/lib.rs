use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use kidwatch_api::{ChatTarget, Client, Contact, Device, Group, Message, Position, Region, State};
use serde::Serialize;
use tauri::{Manager, State as TState};
use tokio::sync::Mutex;

mod calls;
mod chat;
mod media;
mod nativecall;

struct AppState {
    client: Mutex<Client>,
    path: PathBuf,
    /// The chat history on disk. Locked before `client`, never the other way round.
    chat: Mutex<chat::Store>,
    calls: Mutex<calls::Calls>,
    native: calls::Native,
}

/// Errors as the UI sees them. `auth` = the user must log in again.
#[derive(Serialize)]
pub(crate) struct UiError {
    pub(crate) message: String,
    pub(crate) auth: bool,
}

impl From<kidwatch_api::Error> for UiError {
    fn from(e: kidwatch_api::Error) -> Self {
        UiError { auth: e.is_auth(), message: e.to_string() }
    }
}

pub(crate) type R<T> = Result<T, UiError>;

fn save(st: &AppState, c: &Client) {
    if let Ok(s) = serde_json::to_string_pretty(&c.state()) {
        let _ = std::fs::write(&st.path, s);
    }
}

#[derive(Serialize)]
struct Status {
    logged_in: bool,
    region: Region,
    /// Our own account id: tells our chat messages from the others.
    qid: Option<String>,
    name: Option<String>,
    phone: Option<String>,
    country_code: Option<String>,
}

#[tauri::command]
async fn status(st: TState<'_, AppState>) -> R<Status> {
    let c = st.client.lock().await;
    let s = c.session();
    Ok(Status {
        logged_in: s.is_some(),
        region: c.state().region,
        qid: s.map(|s| s.qid.clone()),
        name: s.and_then(|s| s.nick_name.clone()),
        phone: s.and_then(|s| s.phone_number.clone()),
        country_code: s.and_then(|s| s.country_code.clone()),
    })
}

/// Signs in on the global server, then on the European one: an account lives on only one of them.
#[tauri::command]
async fn login(st: TState<'_, AppState>, country_code: String, phone: String, password: String) -> R<Status> {
    let mut c = st.client.lock().await;
    let tz = iana_time_zone::get_timezone().unwrap_or_else(|_| "Etc/UTC".into());
    let cc = format!("+{}", country_code.trim().trim_start_matches('+'));
    let phone = phone.trim().trim_start_matches('0').to_string();
    let mut r = Err(kidwatch_api::Error::NotLoggedIn);
    for region in [Region::Global, Region::Eu] {
        c.set_region(region);
        r = c.login(&cc, &phone, &password, &tz).await;
        // 2605 = wrong number or password, which is also the answer for an account of the other server.
        if !matches!(r, Err(kidwatch_api::Error::Api { code: 2605, .. })) {
            break;
        }
    }
    save(&st, &c);
    let s = r?;
    Ok(Status {
        logged_in: true,
        region: c.state().region,
        qid: Some(s.qid),
        name: s.nick_name,
        phone: s.phone_number,
        country_code: s.country_code,
    })
}

/// Where a session file made elsewhere (kidwatch-cli's `session.json`) is picked up.
/// On Android that folder can be written with `adb push`.
fn import_path(app: &tauri::AppHandle) -> PathBuf {
    if cfg!(target_os = "android") {
        PathBuf::from(format!("/sdcard/Android/data/{}/files/session.json", app.config().identifier))
    } else {
        app.path().app_data_dir().unwrap_or_default().join("import").join("session.json")
    }
}

#[tauri::command]
fn import_location(app: tauri::AppHandle) -> String {
    import_path(&app).display().to_string()
}

/// Sign in with the session file of the import folder instead of a password.
#[tauri::command]
async fn import_session(app: tauri::AppHandle, st: TState<'_, AppState>) -> R<Status> {
    let path = import_path(&app);
    let fail = |m: String| UiError { message: m, auth: false };
    let text = std::fs::read_to_string(&path).map_err(|e| fail(format!("Cannot read {}: {e}", path.display())))?;
    adopt_session(st, &text, &path.display().to_string()).await
}

/// Same, with the content of a file the user picked in the window (desktop).
#[tauri::command]
async fn import_session_text(st: TState<'_, AppState>, text: String) -> R<Status> {
    adopt_session(st, &text, "The chosen file").await
}

async fn adopt_session(st: TState<'_, AppState>, text: &str, what: &str) -> R<Status> {
    let fail = |m: String| UiError { message: m, auth: false };
    let state: State = serde_json::from_str(text).map_err(|e| fail(format!("{what} is not a session file: {e}")))?;
    if state.session.is_none() {
        return Err(fail(format!("{what} holds no signed-in session.")));
    }
    let mut c = st.client.lock().await;
    let old = c.state();
    *c = Client::new(state);
    // Check it with the server before keeping it.
    if let Err(e) = c.devices().await {
        *c = Client::new(old);
        return Err(e.into());
    }
    save(&st, &c);
    drop(c);
    status(st).await
}

#[tauri::command]
async fn logout(st: TState<'_, AppState>) -> R<()> {
    let mut c = st.client.lock().await;
    c.logout().await?;
    save(&st, &c);
    Ok(())
}

#[tauri::command]
async fn devices(st: TState<'_, AppState>) -> R<Vec<Device>> {
    let c = st.client.lock().await;
    Ok(c.devices().await?)
}

#[tauri::command]
async fn last_position(st: TState<'_, AppState>, device_id: String) -> R<Option<Position>> {
    let c = st.client.lock().await;
    let r = c.last_position(&device_id).await?;
    save(&st, &c);
    Ok(r)
}

/// Ask for a fresh fix, then poll `lastpos` until it changes (max ~60 s).
#[tauri::command]
async fn locate(st: TState<'_, AppState>, device_id: String) -> R<Option<Position>> {
    let before = {
        let c = st.client.lock().await;
        let before = c.last_position(&device_id).await.ok().flatten();
        c.request_locate(&device_id).await?;
        before
    };
    let t0 = before.as_ref().and_then(|p| p.locate_time);
    for _ in 0..12 {
        tokio::time::sleep(Duration::from_secs(5)).await;
        // Lock only per poll so other commands stay responsive.
        let c = st.client.lock().await;
        if let Ok(Some(p)) = c.last_position(&device_id).await {
            if p.locate_time != t0 {
                return Ok(Some(p));
            }
        }
    }
    Ok(before)
}

#[tauri::command]
async fn history(st: TState<'_, AppState>, device_id: String, date: String) -> R<Vec<Position>> {
    let c = st.client.lock().await;
    Ok(c.history(&device_id, &date).await?)
}

/// Steps today and the daily goal.
#[tauri::command]
async fn steps(st: TState<'_, AppState>, device_id: String) -> R<serde_json::Value> {
    let c = st.client.lock().await;
    Ok(c.sport_info(&device_id).await?)
}

#[tauri::command]
async fn ring(st: TState<'_, AppState>, device_id: String) -> R<()> {
    let c = st.client.lock().await;
    Ok(c.ring(&device_id, 30).await?)
}

#[tauri::command]
async fn groups(st: TState<'_, AppState>) -> R<Vec<Group>> {
    let c = st.client.lock().await;
    Ok(c.groups().await?)
}

/// The server answers at most this many messages at a time.
const PAGE: usize = 100;

/// The chat messages newer than `after` (0 = the whole history kept on this machine). What the
/// server has that we do not is added to the history first.
#[tauri::command]
async fn messages(st: TState<'_, AppState>, after: i64) -> R<Vec<Message>> {
    let mut store = st.chat.lock().await;
    let fetched = {
        let c = st.client.lock().await;
        let qid = c.session().map(|s| s.qid.clone()).ok_or(kidwatch_api::Error::NotLoggedIn)?;
        store.open(st.path.parent().unwrap_or(std::path::Path::new(".")), &qid);
        let mut all = Vec::new();
        let mut from = store.last();
        let mut r = Ok(());
        // Several pages when a lot came while the app was closed.
        for _ in 0..10 {
            match c.messages(from).await {
                Ok(page) => {
                    let n = page.len();
                    let newest = page.iter().filter_map(|m| m.msg_id).max().unwrap_or(from);
                    all.extend(page);
                    if n < PAGE || newest <= from {
                        break;
                    }
                    from = newest;
                }
                Err(e) => {
                    r = Err(e);
                    break;
                }
            }
        }
        r.map(|_| all)
    };
    let mut out = Vec::new();
    match fetched {
        Ok(new) => out = store.add(new),
        // Without the server the history is still shown; the next check reports the error.
        Err(_) if after == 0 && !store.is_empty() => {}
        Err(e) => return Err(e.into()),
    }
    let mut msgs = store.after(after);
    msgs.append(&mut out);
    Ok(msgs)
}

fn target(direct: bool) -> ChatTarget {
    if direct {
        ChatTarget::Direct
    } else {
        ChatTarget::Group
    }
}

/// The people in a watch's contact list, with their phone numbers.
#[tauri::command]
async fn contacts(st: TState<'_, AppState>, device_id: String) -> R<Vec<Contact>> {
    let c = st.client.lock().await;
    Ok(c.contacts(&device_id).await?)
}

fn fail(m: impl Into<String>) -> UiError {
    UiError { message: m.into(), auth: false }
}

/// The send commands: `direct` = to the watch alone, else to its family group.
#[tauri::command]
async fn send_text(st: TState<'_, AppState>, device_id: String, direct: bool, text: String) -> R<()> {
    let c = st.client.lock().await;
    Ok(c.send_text(&device_id, target(direct), &text).await?)
}

#[tauri::command]
async fn send_sticker(st: TState<'_, AppState>, device_id: String, direct: bool, id: u32) -> R<()> {
    let c = st.client.lock().await;
    Ok(c.send_sticker(&device_id, target(direct), id).await?)
}

/// `data`: a JPEG file in base64 (the page has already made it small enough).
#[tauri::command]
async fn send_image(st: TState<'_, AppState>, device_id: String, direct: bool, data: String) -> R<()> {
    let jpeg = base64::engine::general_purpose::STANDARD.decode(data.trim()).map_err(|_| fail("the picture did not arrive whole"))?;
    let c = st.client.lock().await;
    c.send_image(&device_id, target(direct), &jpeg).await?;
    Ok(())
}

/// Sends the recording the Android side made (`MainActivity.Bridge.voiceStop` gives its path).
#[tauri::command]
async fn send_voice(st: TState<'_, AppState>, device_id: String, direct: bool, path: String) -> R<()> {
    let amr = std::fs::read(&path);
    let _ = std::fs::remove_file(&path);
    let amr = amr.map_err(|e| kidwatch_api::Error::Decode(format!("recording not found: {e}")))?;
    let c = st.client.lock().await;
    c.send_voice(&device_id, target(direct), &amr).await?;
    Ok(())
}

/// Sends a recording the page made itself (the Windows program). `pcm`: base64 of 16-bit
/// little-endian samples, mono, 8 kHz; it is turned into the AMR file the watch plays.
#[tauri::command]
async fn send_voice_pcm(st: TState<'_, AppState>, device_id: String, direct: bool, pcm: String) -> R<()> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(pcm.trim()).map_err(|_| fail("the recording did not arrive whole"))?;
    let samples: Vec<i16> = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    let amr = media::pcm_to_amr(&samples).ok_or_else(|| fail("nothing was recorded"))?;
    let c = st.client.lock().await;
    c.send_voice(&device_id, target(direct), &amr).await?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    run_with(tauri::generate_context!(), true)
}

/// Runs the app with the configuration of the calling project (kidwatch-windows has its own).
/// `calls`: watch for calls from the watch.
pub fn run_with(context: tauri::Context, calls: bool) {
    tauri::Builder::default()
        .setup(move |app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let path = dir.join("session.json");
            let read = |p: &std::path::Path| std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<State>(&s).ok());
            let mut state = read(&path);
            // Not signed in: take the session file from the import folder, if one is there.
            if state.as_ref().map_or(true, |s| s.session.is_none()) {
                if let Some(s) = read(&import_path(app.handle())).filter(|s| s.session.is_some()) {
                    state = Some(s);
                }
            }
            let state = state.unwrap_or_else(|| State::new(Region::Global));
            let client = Client::new(state);
            let st = AppState { client: Mutex::new(client), path, chat: Default::default(), calls: Default::default(), native: calls::Native::start() };
            // Persist the generated device id right away: the session is probably bound to it.
            if let Ok(c) = st.client.try_lock() {
                save(&st, &c);
            }
            app.manage(st);
            tauri::async_runtime::spawn(media::purge_daily(app.handle().clone()));
            if calls {
                tauri::async_runtime::spawn(calls::watch(app.handle().clone()));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            status, login, import_session, import_session_text, import_location, logout, devices, last_position, locate, history, steps, ring, groups, contacts, messages, send_text, send_sticker, send_image, send_voice, send_voice_pcm, media::media,
            calls::call_start, calls::call_answer, calls::call_end, calls::call_joined, calls::call_pending, calls::native_port, calls::call_log,
            nativecall::native_call_join, nativecall::native_call_devices, nativecall::native_call_camera, nativecall::native_call_microphone, nativecall::native_call_views, nativecall::native_call_leave
        ])
        .run(context)
        .expect("error while running KidWatch");
}
