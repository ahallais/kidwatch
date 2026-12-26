//! Video and voice calls with the watch: signalling through the watch cloud, and the media-room
//! credentials from Qihoo's "livecloud" server. The media itself is Agora RTC, handled by the app.
//! See `re/NOTES.md`, section "Calls".

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha1::{Digest, Sha1};

use crate::{crypto, now_ms, Client, Error, Lenient, Method, Region, Result};

/// `cmd` of a [`CallMsg`].
pub const CMD_INVITE: i64 = 11;
pub const CMD_ANSWER: i64 = 12;
pub const CMD_HANGUP: i64 = 15;

/// `reason` of a hang-up.
pub const END_NORMAL: i64 = 1501;
pub const END_DECLINED: i64 = 1502;
pub const END_CANCELLED: i64 = 1503;
pub const END_BUSY: i64 = 1505;
pub const END_ERROR: i64 = 1506;
pub const END_NO_ANSWER: i64 = 1508;

pub const TALK_VOICE: i64 = 0;
pub const TALK_VIDEO: i64 = 1;

/// The watch family we know how to call: `a_video_call_type` = `360cloud_agora_zx307`.
pub const VENDOR_AGORA_ZX307: i64 = 8;

const LIVE_CHANNEL: &str = "kid_video_TOMICO";
const LIVE_APP_KEY: &str = "d35e3a1c0c89b4741985a4d3fb0b1940";
const LIVE_SECRET: &str = "2af2b134ff20e8a8141c9f574e3a4cdc";
const LIVE_VERSION: &str = "3.8.1.26060201";

fn num<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<i64, D::Error> {
    Ok(i64::from_value(Value::deserialize(d)?).unwrap_or(0))
}
fn text<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    Ok(String::from_value(Value::deserialize(d)?).unwrap_or_default())
}

/// One signalling message. The watch sends numbers as strings; we send them as numbers like the app.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct CallMsg {
    #[serde(default, deserialize_with = "num")]
    pub cmd: i64,
    /// Media user id of the sender: `"1" + video_call_id` for a parent, `"2" + …` for a watch.
    #[serde(default, deserialize_with = "text")]
    pub from_uid: String,
    /// Account id of the sender: the parent's qid or the watch's device id.
    #[serde(default, deserialize_with = "text")]
    pub from_id: String,
    #[serde(default, deserialize_with = "num")]
    pub msg_id: i64,
    #[serde(default, deserialize_with = "num")]
    pub reason: i64,
    /// Also the name of the media channel.
    #[serde(default, deserialize_with = "text")]
    pub room_id: String,
    #[serde(default, deserialize_with = "num")]
    pub talk_type: i64,
    #[serde(default, deserialize_with = "text")]
    pub to_uid: String,
    #[serde(default, deserialize_with = "num")]
    pub vendor_id: i64,
}

/// A signalling message as the server hands it out.
#[derive(Debug, Clone)]
pub struct ReceivedCallMsg {
    /// Server id, to ask for newer ones.
    pub id: i64,
    /// Milliseconds.
    pub push_time: i64,
    pub msg: CallMsg,
}

/// What it takes to join the media channel of a room.
#[derive(Debug, Clone, Serialize)]
pub struct RoomAuth {
    pub app_id: String,
    pub token: String,
    /// Seconds between two `room_heartbeat` calls.
    pub heartbeat_secs: u64,
}

impl Client {
    /// Our media user id, or `None` when the account has no `video_call_id`.
    pub fn call_uid(&self) -> Option<String> {
        self.session().and_then(|s| s.video_call_id.as_ref()).map(|v| format!("1{v}"))
    }

    /// Send a signalling message to a watch (`device_id`).
    pub async fn send_call_msg(&self, device_id: &str, msg: &CallMsg) -> Result<()> {
        let json = serde_json::to_string(msg).map_err(|e| Error::Decode(e.to_string()))?;
        self.typed::<Value>(
            "parents/sendMessage",
            Method::Post,
            &[
                ("business_type", "10001".into()),
                ("offline", "1".into()),
                ("expire_time", "4320".into()),
                ("target_type", "2".into()),
                ("target_id", device_id.into()),
                ("content", base64::engine::general_purpose::STANDARD.encode(json)),
            ],
        )
        .await
        .map(|_| ())
    }

    /// Signalling messages newer than `after` (a server id, 0 for all the server still holds).
    /// The phone app gets these by push; asking for message type 10001 works as well.
    /// As in `messages`, the server is asked with `msg_id` 0: any other value gets an empty list.
    pub async fn call_messages(&self, after: i64) -> Result<Vec<ReceivedCallMsg>> {
        let v: Value = self
            .typed(
                "parents/getmsg",
                Method::Post,
                &[("msg_id", "0".into()), ("length", "100".into()), ("msg_type", "10001".into())],
            )
            .await?;
        let mut out = Vec::new();
        for m in v.get("msg_list").and_then(Value::as_array).into_iter().flatten() {
            let field = |k: &str| m.get(k).cloned().and_then(i64::from_value).unwrap_or(0);
            if field("business_type") != 10001 {
                continue;
            }
            let Some(content) = m.get("content").and_then(Value::as_str) else { continue };
            let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(content.trim()) else { continue };
            let Ok(msg) = serde_json::from_slice::<CallMsg>(&raw) else { continue };
            out.push(ReceivedCallMsg { id: field("msg_id"), push_time: field("push_time"), msg });
        }
        out.retain(|m| m.id > after);
        out.sort_by_key(|m| m.id);
        Ok(out)
    }

    // ------------------------------------------------------------ media room (livecloud)

    fn live_base(&self) -> &'static str {
        match self.state.region {
            Region::Eu => "https://iotbear-eu.live.360.cn",
            Region::Global => "https://iotbear.live.360.cn",
        }
    }

    async fn live(&self, post: bool, path: &str, room: &str, uid: &str, extra: &[(&str, &str)]) -> Result<Value> {
        let mut rnd = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut rnd);
        let sid: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
        let ts = (now_ms() / 1000).to_string();
        let mut p: Vec<(&str, &str)> = vec![
            ("app_name", LIVE_CHANNEL),
            ("sid", &sid),
            ("ts", &ts),
            ("ostype", "android"),
            ("ver", LIVE_VERSION),
            ("platform", "video"),
            ("room_id", room),
            ("uid", uid),
        ];
        p.extend_from_slice(extra);
        let auth = live_authorization(path, &p, room, uid);
        let url = format!("{}{}", self.live_base(), path);
        let req = if post { self.http.post(&url).form(&p) } else { self.http.get(&url).query(&p) };
        let body = req.header("Authorization", auth).send().await?.text().await?;
        if self.debug {
            eprintln!("<< {path}  {body}");
        }
        let v: Value = serde_json::from_str(&body).map_err(|e| Error::Decode(format!("{e}: {body}")))?;
        let errno = v.get("errno").cloned().and_then(i64::from_value).unwrap_or(-1);
        if errno != 0 {
            let msg = v.get("errmsg").and_then(Value::as_str).unwrap_or("").to_string();
            return Err(Error::Api { code: errno, msg: format!("media server: {msg}") });
        }
        Ok(v)
    }

    /// Ask for the Agora app id and token of `room`, for our media user id `uid`.
    pub async fn room_auth(&self, room: &str, uid: &str) -> Result<RoomAuth> {
        let v = self.live(false, "/stream/roomPubrtc", room, uid, &[("vendor", "agora")]).await?;
        let rtc = &v["data"]["pubrtc"];
        let app_id = rtc["appId"].as_str().unwrap_or("").to_string();
        if app_id.is_empty() {
            return Err(Error::Decode(format!("no media app id in {v}")));
        }
        let beat = v["data"]["room"]["heartbeat_duration"].clone();
        Ok(RoomAuth {
            app_id,
            token: rtc["token"].as_str().unwrap_or("").to_string(),
            heartbeat_secs: i64::from_value(beat).filter(|s| *s > 3).unwrap_or(15) as u64,
        })
    }

    /// Tell the media server we are in the room (the app does it once the channel is joined).
    pub async fn room_join(&self, room: &str, uid: &str) -> Result<()> {
        self.live(true, "/room/join", room, uid, &[("bind", "0"), ("vendor", "agora")]).await.map(|_| ())
    }

    pub async fn room_heartbeat(&self, room: &str, uid: &str) -> Result<()> {
        self.live(true, "/room/userHeartbeat", room, uid, &[]).await.map(|_| ())
    }
}

fn sha1_hex(s: &str) -> String {
    Sha1::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// `Authorization` header of the livecloud server. The separator really is backslash + `n`.
fn live_authorization(path: &str, params: &[(&str, &str)], room: &str, uid: &str) -> String {
    let mut sorted: Vec<&(&str, &str)> = params.iter().filter(|(_, v)| !v.is_empty()).collect();
    sorted.sort_by_key(|(k, _)| *k);
    let sign = crypto::md5_hex(&sorted.iter().map(|(k, v)| format!("{k}__{v}")).collect::<String>());
    let usign = crypto::md5_hex(&format!("app_name__{LIVE_CHANNEL}room_id__{room}uid__{uid}{LIVE_SECRET}"));
    format!("{LIVE_APP_KEY}:{}", sha1_hex(&format!("{path}\\n{sign}\\n{usign}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorization_matches_reference() {
        let p = [
            ("app_name", LIVE_CHANNEL),
            ("sid", "0123456789abcdef0123456789abcdef"),
            ("ts", "1766430000"),
            ("ostype", "android"),
            ("ver", LIVE_VERSION),
            ("platform", "video"),
            ("room_id", "112345678_1766430000000"),
            ("uid", "112345678"),
            ("vendor", "agora"),
        ];
        assert_eq!(
            live_authorization("/stream/roomPubrtc", &p, "112345678_1766430000000", "112345678"),
            "d35e3a1c0c89b4741985a4d3fb0b1940:6b853350c6772da17af617b5ee22f6928ca77bf8"
        );
    }

    #[test]
    fn watch_invite_parses() {
        let m: CallMsg = serde_json::from_str(
            r#"{"cmd":11,"from_uid":"212345678","room_id":"0123456789abcdef_1797994214","msg_id":"1797969014000","to_uid":"112345678","from_id":"0123456789abcdef","vendor_id":"8","talk_type":1}"#,
        )
        .unwrap();
        assert_eq!((m.cmd, m.vendor_id, m.msg_id, m.reason), (11, 8, 1797969014000, 0));
    }
}
