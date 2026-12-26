//! Calls with the watch: signalling and call state. The media (Agora) lives in the Android code,
//! which the page drives; see `MainActivity.kt` and `Calls.kt`. On Windows it is in `nativecall.rs`.
//!
//! The phone app learns about calls by push. Without Google services we ask the server for
//! signalling messages every few seconds instead.

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use kidwatch_api::call::{self, CallMsg};
use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, State as TState};

use crate::{AppState, UiError, R};

/// An invite older than this is not worth ringing for (the watch gives up after 45 s).
const INVITE_MAX_AGE_MS: i64 = 60_000;
const POLL_IDLE: Duration = Duration::from_secs(3);
const POLL_IN_CALL: Duration = Duration::from_secs(1);

struct Active {
    device_id: String,
    room_id: String,
    peer_uid: String,
    talk_type: i64,
    outgoing: bool,
    /// Seconds between two keep-alive calls to the media server.
    heartbeat: u64,
}

/// A call the watch is asking for.
#[derive(Clone, Serialize)]
pub struct Incoming {
    device_id: String,
    room_id: String,
    talk_type: i64,
    #[serde(skip)]
    from_uid: String,
    #[serde(skip)]
    vendor_id: i64,
}

#[derive(Default)]
pub struct Calls {
    active: Option<Active>,
    incoming: Option<Incoming>,
    /// Newest signalling message seen (server id).
    last_id: i64,
    /// Rooms that are over: the watch repeats its messages.
    done: Vec<String>,
}

impl Calls {
    fn finish(&mut self, room: &str) {
        self.done.push(room.to_string());
        if self.done.len() > 20 {
            self.done.remove(0);
        }
    }
}

/// What the page hands to the Android side to join the media channel.
#[derive(Serialize)]
pub struct JoinInfo {
    app_id: String,
    token: String,
    channel: String,
    uid: i64,
    peer_uid: i64,
    talk_type: i64,
}

/// One-way line to the Android code, for what must work while the page is in the background:
/// `ring` (come to the front and ring) and `stop`. It is a loopback socket the Android side connects to.
#[derive(Clone)]
pub struct Native {
    conns: Arc<std::sync::Mutex<Vec<TcpStream>>>,
    port: u16,
}

impl Native {
    pub fn start() -> Self {
        let conns: Arc<std::sync::Mutex<Vec<TcpStream>>> = Default::default();
        let mut port = 0;
        if let Ok(l) = TcpListener::bind(("127.0.0.1", 0)) {
            port = l.local_addr().map(|a| a.port()).unwrap_or(0);
            let conns = conns.clone();
            std::thread::spawn(move || {
                for s in l.incoming().flatten() {
                    conns.lock().unwrap().push(s);
                }
            });
        }
        Native { conns, port }
    }

    fn notify(&self, word: &str) {
        self.conns.lock().unwrap().retain_mut(|s| s.write_all(format!("{word}\n").as_bytes()).is_ok());
    }
}

fn err(message: impl Into<String>) -> UiError {
    UiError { message: message.into(), auth: false }
}

fn uid_number(uid: &str) -> R<i64> {
    uid.parse::<i32>().map(i64::from).map_err(|_| err(format!("unexpected call id {uid}")))
}

fn message(cmd: i64, reason: i64, me: (&str, &str), to_uid: &str, room: &str, talk_type: i64, vendor_id: i64) -> CallMsg {
    CallMsg {
        cmd,
        from_uid: me.0.to_string(),
        from_id: me.1.to_string(),
        msg_id: now_ms(),
        reason,
        room_id: room.to_string(),
        talk_type,
        to_uid: to_uid.to_string(),
        vendor_id,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Our media user id and account id.
fn me(c: &kidwatch_api::Client) -> R<(String, String)> {
    let qid = c.session().map(|s| s.qid.clone()).ok_or_else(|| UiError::from(kidwatch_api::Error::NotLoggedIn))?;
    let uid = c.call_uid().ok_or_else(|| err("This session has no call id yet: sign out and sign in again."))?;
    Ok((uid, qid))
}

/// Call a watch. `peer_call_id` is the watch's `video_call_id`.
#[tauri::command]
pub async fn call_start(st: TState<'_, AppState>, device_id: String, peer_call_id: String, talk_type: i64) -> R<JoinInfo> {
    let mut calls = st.calls.lock().await;
    if calls.active.is_some() || calls.incoming.is_some() {
        return Err(err("Another call is in progress."));
    }
    let c = st.client.lock().await;
    let (uid, qid) = me(&c)?;
    let peer_uid = format!("2{peer_call_id}");
    let room = format!("{uid}_{}", now_ms());
    let auth = c.room_auth(&room, &uid).await?;
    let invite = message(call::CMD_INVITE, 0, (&uid, &qid), &peer_uid, &room, talk_type, call::VENDOR_AGORA_ZX307);
    c.send_call_msg(&device_id, &invite).await?;
    let heartbeat = auth.heartbeat_secs;
    let info = JoinInfo {
        app_id: auth.app_id,
        token: auth.token,
        channel: room.clone(),
        uid: uid_number(&uid)?,
        peer_uid: uid_number(&peer_uid)?,
        talk_type,
    };
    calls.active = Some(Active { device_id, room_id: room, peer_uid, talk_type, outgoing: true, heartbeat });
    Ok(info)
}

/// Take the call the watch is asking for.
#[tauri::command]
pub async fn call_answer(st: TState<'_, AppState>) -> R<JoinInfo> {
    let mut calls = st.calls.lock().await;
    let inc = calls.incoming.clone().ok_or_else(|| err("The call is over."))?;
    st.native.notify("stop");
    let c = st.client.lock().await;
    let (uid, qid) = me(&c)?;
    let auth = c.room_auth(&inc.room_id, &uid).await?;
    let answer = message(call::CMD_ANSWER, 0, (&uid, &qid), &inc.from_uid, &inc.room_id, inc.talk_type, inc.vendor_id);
    c.send_call_msg(&inc.device_id, &answer).await?;
    let heartbeat = auth.heartbeat_secs;
    let info = JoinInfo {
        app_id: auth.app_id,
        token: auth.token,
        channel: inc.room_id.clone(),
        uid: uid_number(&uid)?,
        peer_uid: uid_number(&inc.from_uid)?,
        talk_type: inc.talk_type,
    };
    calls.incoming = None;
    calls.active = Some(Active { device_id: inc.device_id, room_id: inc.room_id, peer_uid: inc.from_uid, talk_type: inc.talk_type, outgoing: false, heartbeat });
    Ok(info)
}

/// Hang up the running call with `reason` (see `kidwatch_api::call::END_*`), or decline the one ringing.
#[tauri::command]
pub async fn call_end(st: TState<'_, AppState>, reason: Option<i64>) -> R<()> {
    let mut calls = st.calls.lock().await;
    st.native.notify("stop");
    let (device, to_uid, room, talk, vendor, reason) = if let Some(a) = calls.active.take() {
        (a.device_id, a.peer_uid, a.room_id, a.talk_type, call::VENDOR_AGORA_ZX307, reason.unwrap_or(call::END_NORMAL))
    } else if let Some(i) = calls.incoming.take() {
        (i.device_id, i.from_uid, i.room_id, i.talk_type, i.vendor_id, call::END_DECLINED)
    } else {
        return Ok(());
    };
    calls.finish(&room);
    drop(calls);
    let c = st.client.lock().await;
    let (uid, qid) = me(&c)?;
    c.send_call_msg(&device, &message(call::CMD_HANGUP, reason, (&uid, &qid), &to_uid, &room, talk, vendor)).await?;
    Ok(())
}

/// The media channel is joined: register in the room and keep it alive, as the phone app does.
#[tauri::command]
pub async fn call_joined(app: AppHandle, st: TState<'_, AppState>) -> R<()> {
    let Some((room, beat)) = st.calls.lock().await.active.as_ref().map(|a| (a.room_id.clone(), a.heartbeat)) else { return Ok(()) };
    let uid = {
        let c = st.client.lock().await;
        let (uid, _) = me(&c)?;
        let _ = c.room_join(&room, &uid).await;
        uid
    };
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        loop {
            tokio::time::sleep(Duration::from_secs(beat.saturating_sub(3).max(5))).await;
            if st.calls.lock().await.active.as_ref().map(|a| a.room_id.as_str()) != Some(room.as_str()) {
                break;
            }
            let _ = st.client.lock().await.room_heartbeat(&room, &uid).await;
        }
    });
    Ok(())
}

/// The call that is ringing, for a page that starts while it rings.
#[tauri::command]
pub async fn call_pending(st: TState<'_, AppState>) -> R<Option<Incoming>> {
    Ok(st.calls.lock().await.incoming.clone())
}

/// Port of the line to the Android code.
#[tauri::command]
pub fn native_port(st: TState<'_, AppState>) -> u16 {
    st.native.port
}

/// Runs for the life of the app: fetches signalling messages and acts on them.
pub async fn watch(app: AppHandle) {
    let st = app.state::<AppState>();
    loop {
        let busy = {
            let calls = st.calls.lock().await;
            calls.active.is_some() || calls.incoming.is_some()
        };
        tokio::time::sleep(if busy { POLL_IN_CALL } else { POLL_IDLE }).await;
        let after = st.calls.lock().await.last_id;
        let msgs = {
            let c = st.client.lock().await;
            if c.session().is_none() {
                continue;
            }
            match c.call_messages(after).await {
                Ok(m) => m,
                Err(_) => continue,
            }
        };
        for m in msgs {
            let mut calls = st.calls.lock().await;
            if m.id <= calls.last_id {
                continue;
            }
            calls.last_id = m.id;
            let msg = m.msg;
            let room = msg.room_id.clone();
            let is_active = calls.active.as_ref().is_some_and(|a| a.room_id == room);
            let is_ringing = calls.incoming.as_ref().is_some_and(|i| i.room_id == room);
            match msg.cmd {
                call::CMD_INVITE => {
                    let stale = now_ms() - m.push_time > INVITE_MAX_AGE_MS;
                    if stale || is_active || is_ringing || calls.done.contains(&room) {
                        continue;
                    }
                    if calls.active.is_some() || calls.incoming.is_some() {
                        calls.finish(&room);
                        drop(calls);
                        let c = st.client.lock().await;
                        if let Ok((uid, qid)) = me(&c) {
                            let busy = message(call::CMD_HANGUP, call::END_BUSY, (&uid, &qid), &msg.from_uid, &room, msg.talk_type, msg.vendor_id);
                            let _ = c.send_call_msg(&msg.from_id, &busy).await;
                        }
                        continue;
                    }
                    let inc = Incoming { device_id: msg.from_id, room_id: room, talk_type: msg.talk_type, from_uid: msg.from_uid, vendor_id: msg.vendor_id };
                    calls.incoming = Some(inc.clone());
                    st.native.notify("ring");
                    let _ = app.emit("call", json!({"type": "incoming", "call": inc}));
                }
                call::CMD_ANSWER if is_active => {
                    if calls.active.as_ref().is_some_and(|a| a.outgoing) {
                        let _ = app.emit("call", json!({"type": "answered"}));
                    }
                }
                call::CMD_HANGUP if is_active || is_ringing => {
                    calls.active = None;
                    calls.incoming = None;
                    calls.finish(&room);
                    st.native.notify("stop");
                    let _ = app.emit("call", json!({"type": "ended", "reason": msg.reason}));
                }
                _ => {}
            }
        }
    }
}

/// A line of the page's call log (the Windows program), kept in `call.log` beside
/// the session file to see afterwards why a call had no picture or sound.
#[tauri::command]
pub fn call_log(st: TState<'_, AppState>, line: String) {
    append_log(&st.path.with_file_name("call.log"), &line);
}

pub(crate) fn append_log(path: &std::path::Path, line: &str) {
    use std::io::Write;
    // Starts again when it gets big.
    if std::fs::metadata(path).is_ok_and(|m| m.len() > 2_000_000) {
        let _ = std::fs::remove_file(path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let line: String = line.chars().take(4000).collect();
        let _ = writeln!(f, "{line}");
    }
}

/// The time now as the page writes it in the call log (UTC, `2026-12-26T08:40:26.109Z`).
#[allow(dead_code)] // only the Windows program's native calls use it
pub(crate) fn stamp() -> String {
    let ms = now_ms();
    let (days, rest) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Days since 1970 to a date (the usual civil-from-days arithmetic).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000)
}
