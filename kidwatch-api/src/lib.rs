//! Unofficial client for the 360 Kids Watch (Botslab E3 Pro and friends) cloud API,
//! reconstructed from the Android app "Safety Watch" 3.3.4. See `re/NOTES.md`.
//!
//! Not affiliated with Qihoo 360 / Botslab.

pub mod call;
pub mod crypto;
pub mod models;

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rand::RngCore;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;

pub use call::{CallMsg, ReceivedCallMsg, RoomAuth};
pub use models::*;
pub(crate) use models::Lenient;

pub const APP_VERSION: &str = "3.3.4";
/// Message types the app asks `parents/getmsg` for (`r5.h#v`).
pub const CHAT_MSG_TYPES: &str = "27,28,29,37,38,39";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Region {
    /// `m.kidswatch-eu.com`
    #[default]
    Eu,
    /// `api.kidswatch-sg.com`: where accounts made with the Play Store app live.
    Global,
}

impl Region {
    pub fn base_url(self) -> &'static str {
        match self {
            Region::Eu => "https://m.kidswatch-eu.com/v2/",
            Region::Global => "https://api.kidswatch-sg.com/v2/",
        }
    }
    fn user_agent(self) -> String {
        // What the Play Store build sends whatever the host ("PosifeV2-…" is another app flavour).
        format!("KidsV2-Android-{APP_VERSION}")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("server error {code}: {msg}")]
    Api { code: i64, msg: String },
    #[error("not logged in")]
    NotLoggedIn,
    #[error("could not decode the response: {0}")]
    Decode(String),
}

impl Error {
    /// The token was rejected (`errcode` 1): the user has to log in again.
    pub fn is_auth(&self) -> bool {
        matches!(self, Error::Api { code: 1, .. } | Error::NotLoggedIn)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Everything worth persisting between runs. Contains the session token: keep it private.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    pub region: Region,
    /// Our stand-in for the phone's `md5(IMEI+ANDROID_ID+SERIAL)`. Keep it stable.
    pub devid: String,
    #[serde(default)]
    pub session: Option<Session>,
    #[serde(default)]
    pub time_offset_ms: i64,
    /// `lang_COUNTRY`, e.g. `fr_FR`.
    #[serde(default = "default_lang")]
    pub lang: String,
}

fn default_lang() -> String {
    "fr_FR".into()
}

impl State {
    pub fn new(region: Region) -> Self {
        let mut b = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut b);
        State {
            region,
            devid: crypto::md5_hex(&hex(&b)),
            session: None,
            time_offset_ms: 0,
            lang: default_lang(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Method {
    Get,
    Post,
}

pub struct Client {
    http: reqwest::Client,
    state: State,
    offset: AtomicI64,
    debug: bool,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Client {
    pub fn new(state: State) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .expect("http client");
        let offset = AtomicI64::new(state.time_offset_ms);
        Client { http, state, offset, debug: std::env::var_os("KIDWATCH_DEBUG").is_some() }
    }

    /// Print every request/response (decrypted) to stderr. Also enabled by `KIDWATCH_DEBUG=1`.
    pub fn set_debug(&mut self, on: bool) {
        self.debug = on;
    }

    pub fn state(&self) -> State {
        let mut s = self.state.clone();
        s.time_offset_ms = self.offset.load(Ordering::Relaxed);
        s
    }

    pub fn session(&self) -> Option<&Session> {
        self.state.session.as_ref()
    }

    pub fn set_region(&mut self, region: Region) {
        self.state.region = region;
    }

    // ---------------------------------------------------------------- transport

    async fn call(&self, path: &str, method: Method, params: &[(&str, String)], salted: bool) -> Result<Value> {
        match self.call_once(path, method, params, salted).await {
            // 80 = clock skew; the response carries the server time. Adjust and retry once.
            Err(Error::Api { code: 80, .. }) => self.call_once(path, method, params, salted).await,
            r => r,
        }
    }

    async fn call_once(&self, path: &str, method: Method, params: &[(&str, String)], salted: bool) -> Result<Value> {
        let (keys, status, body) = self.exchange(path, method, params, salted, None).await?;
        self.read_json(&keys, status, &String::from_utf8_lossy(&body))
    }

    /// One HTTP exchange. With `upload`, the parameters travel in the URL and the body is the file,
    /// encrypted with the same key (`rd.m#e`, `ug.h`). Returns the raw response body.
    async fn exchange(
        &self,
        path: &str,
        method: Method,
        params: &[(&str, String)],
        salted: bool,
        upload: Option<&[u8]>,
    ) -> Result<(crypto::Keys, reqwest::StatusCode, Vec<u8>)> {
        let ts = (now_ms() + self.offset.load(Ordering::Relaxed)).to_string();
        let mut rnd = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut rnd);
        let seed = crypto::md5_hex(&hex(&rnd));
        let id = crypto::md5_hex(&self.state.devid);

        let mut plain: Vec<(String, String)> = params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        plain.push(("ts".into(), ts.clone()));
        plain.push(("seed".into(), seed.clone()));
        plain.push(("m2".into(), self.state.devid.clone()));

        let sess = self.state.session.as_ref();
        let creds = sess.map(|s| crypto::Creds { token: &s.token, secret: &s.secret, qid: &s.qid });
        let keys = crypto::derive_keys(&seed, &ts, &id, creds.as_ref(), salted);
        let plain_q = crypto::java_url_encode(&plain);
        let p = crypto::encrypt(&keys, plain_q.as_bytes());

        let token = sess.map(|s| s.token.clone()).unwrap_or_default();
        let mut query = vec![("token", token), ("seed", seed), ("id", id), ("ts", ts)];
        let url = format!("{}{}", self.state.region.base_url(), path);
        let req = match method {
            Method::Get => {
                query.push(("p", p));
                self.http.get(&url).query(&query)
            }
            Method::Post => match upload {
                Some(file) => {
                    query.push(("p", p));
                    self.http
                        .post(&url)
                        .query(&query)
                        .header("Content-Type", "application/octet-stream")
                        .body(crypto::encrypt_bytes(&keys, file))
                }
                None => self.http.post(&url).query(&query).form(&[("p", p)]),
            },
        };
        let req = req
            .header("User-Agent", self.state.region.user_agent())
            .header("Accept-Language", &self.state.lang);
        if self.debug {
            let shown: Vec<_> = plain.iter().map(|(k, v)| if k == "password" { (k.as_str(), "***") } else { (k.as_str(), v.as_str()) }).collect();
            eprintln!(">> {} {url}  {shown:?}", if method == Method::Get { "GET" } else { "POST" });
        }

        let resp = req.send().await?;
        let status = resp.status();
        let body = resp.bytes().await?.to_vec();
        Ok((keys, status, body))
    }

    /// Decrypt (when needed) and check a JSON answer.
    fn read_json(&self, keys: &crypto::Keys, status: reqwest::StatusCode, body: &str) -> Result<Value> {
        let trimmed = body.trim();
        let json_text = if trimmed.starts_with('{') && trimmed.ends_with('}') {
            trimmed.to_string()
        } else {
            match crypto::decrypt(keys, trimmed) {
                Some(b) => String::from_utf8_lossy(&b).into_owned(),
                None => {
                    if self.debug {
                        eprintln!("<< HTTP {status}  undecodable: {}", &trimmed[..trimmed.len().min(300)]);
                    }
                    return Err(Error::Decode(format!("HTTP {status}: {}", &trimmed[..trimmed.len().min(200)])));
                }
            }
        };
        if self.debug {
            eprintln!("<< HTTP {status}  {json_text}");
        }
        let v: Value = serde_json::from_str(&json_text).map_err(|e| Error::Decode(format!("{e}: {json_text}")))?;
        let env: Envelope = serde_json::from_value(v.clone()).unwrap_or_default();
        if env.errcode == 80 {
            if let Some(t) = env.time.filter(|t| *t != 0) {
                self.offset.store(t - now_ms(), Ordering::Relaxed);
            }
        }
        if env.errcode != OK {
            return Err(Error::Api { code: env.errcode, msg: env.errmsg.unwrap_or_default() });
        }
        Ok(v)
    }

    async fn typed<T: DeserializeOwned>(&self, path: &str, method: Method, params: &[(&str, String)]) -> Result<T> {
        if self.state.session.is_none() {
            return Err(Error::NotLoggedIn);
        }
        let v = self.call(path, method, params, false).await?;
        serde_json::from_value(v.clone()).map_err(|e| Error::Decode(format!("{e}: {v}")))
    }

    /// Call any endpoint (see `re/endpoints_raw.txt`) and get the raw JSON back.
    pub async fn raw(&self, path: &str, get: bool, params: &[(&str, String)]) -> Result<Value> {
        self.call(path, if get { Method::Get } else { Method::Post }, params, path.starts_with("loginV2/")).await
    }

    // ---------------------------------------------------------------- auth

    /// Phone number + password login. `country_code` like `+33`, `phone` without the leading 0 or prefix.
    pub async fn login(&mut self, country_code: &str, phone: &str, password: &str, time_zone: &str) -> Result<Session> {
        self.state.session = None;
        let params = [
            ("country_code", country_code.to_string()),
            ("phone_number", phone.to_string()),
            ("password", crypto::md5_hex(password)),
            ("time_zone", time_zone.to_string()),
            ("user_lang", self.state.lang.clone()),
        ];
        let v = self.call("login/postIndex", Method::Get, &params, false).await?;
        let s: Session = serde_json::from_value(v.clone()).map_err(|e| Error::Decode(format!("{e}: {v}")))?;
        self.state.session = Some(s.clone());
        Ok(s)
    }

    pub async fn logout(&mut self) -> Result<()> {
        if let Some(s) = &self.state.session {
            let _ = self.call("parents/logout", Method::Get, &[("qid", s.qid.clone())], false).await;
        }
        self.state.session = None;
        Ok(())
    }

    // ---------------------------------------------------------------- devices & location

    pub async fn devices(&self) -> Result<Vec<Device>> {
        Ok(self.typed::<DeviceList>("parents/kids", Method::Post, &[]).await?.kids_list)
    }

    pub async fn device_info(&self, device_id: &str) -> Result<Device> {
        self.typed("kids/getinfo", Method::Post, &[("device_id", device_id.into())]).await
    }

    /// Last known position (and battery).
    pub async fn last_position(&self, device_id: &str) -> Result<Option<Position>> {
        let r: LastPos = self.typed("kids/lastpos", Method::Get, &[("device_id", device_id.into())]).await?;
        Ok(r.device_pos.into_iter().find(|p| p.device_id.as_deref().map_or(true, |d| d == device_id)).map(Position::normalize))
    }

    /// Ask the watch to locate itself now. The fix shows up in `last_position` some seconds later.
    pub async fn request_locate(&self, device_id: &str) -> Result<()> {
        self.call("kids/currentpos", Method::Get, &[("device_id", device_id.into())], false).await.map(|_| ())
    }

    /// Track for one day, `date` as `yyyy-MM-dd`.
    pub async fn history(&self, device_id: &str, date: &str) -> Result<Vec<Position>> {
        let r: HistoryPos = self
            .typed("kids/historypos", Method::Post, &[("device_id", device_id.into()), ("info_date", date.into())])
            .await?;
        Ok(r.history_pos.into_iter().map(Position::normalize).collect())
    }

    /// Steps etc. for today, raw.
    pub async fn sport_info(&self, device_id: &str) -> Result<Value> {
        self.typed("kids/sportinfo", Method::Post, &[("device_id", device_id.into())]).await
    }

    // ---------------------------------------------------------------- remote control

    /// Make the watch ring for `seconds`.
    pub async fn ring(&self, device_id: &str, seconds: u32) -> Result<()> {
        self.typed::<Value>(
            "remotecontrol/buzzing",
            Method::Post,
            &[("device_id", device_id.into()), ("is_on", "1".into()), ("time", seconds.to_string())],
        )
        .await
        .map(|_| ())
    }

    // ---------------------------------------------------------------- chat

    pub async fn groups(&self) -> Result<Vec<Group>> {
        Ok(self.typed::<GroupList>("group/query", Method::Post, &[]).await?.group_list)
    }

    /// The people in a watch's contact list, with their phone numbers.
    pub async fn contacts(&self, device_id: &str) -> Result<Vec<Contact>> {
        Ok(self.typed::<ContactList>("family/query", Method::Post, &[("device_id", device_id.into())]).await?.member_list)
    }

    /// Messages newer than `after_msg_id` (0 = all the server gives: the newest 100 it still keeps).
    ///
    /// The server is always asked with `msg_id` 0 and the older ones are dropped here: with any
    /// other `msg_id` it answers an empty list, also when newer messages exist (seen 2026-12-25).
    pub async fn messages(&self, after_msg_id: i64) -> Result<Vec<Message>> {
        let r: MessageList = self
            .typed(
                "parents/getmsg",
                Method::Post,
                &[("msg_id", "0".into()), ("length", "100".into()), ("msg_type", CHAT_MSG_TYPES.into())],
            )
            .await?;
        Ok(r.msg_list.into_iter().filter(|m| m.msg_id.is_none_or(|id| id > after_msg_id)).collect())
    }

    /// Send a text to a watch (`device_id`), to it alone or to its family group.
    pub async fn send_text(&self, device_id: &str, to: ChatTarget, text: &str) -> Result<()> {
        self.typed::<Value>(
            "userchat/sendphrase",
            Method::Post,
            &[("target", device_id.into()), ("target_type", to.target_type().into()), ("content", text.into())],
        )
        .await
        .map(|_| ())
    }

    /// Send one of the watch's stickers (`emoticon_id`, e.g. 1014 = thumbs up; `rd/m.java#b`).
    pub async fn send_sticker(&self, device_id: &str, to: ChatTarget, emoticon_id: u32) -> Result<()> {
        self.typed::<Value>(
            "userchat/sendemoticon",
            Method::Post,
            &[("target", device_id.into()), ("target_type", to.target_type().into()), ("emoticon_id", emoticon_id.to_string())],
        )
        .await
        .map(|_| ())
    }

    /// Send a voice message. `amr` is an AMR-NB file (`#!AMR` header, 8 kHz mono; the phone
    /// app records at 5.15 kbit/s). Returns the server's `voice_key`.
    pub async fn send_voice(&self, device_id: &str, to: ChatTarget, amr: &[u8]) -> Result<String> {
        let ms = amr_duration_ms(amr).ok_or_else(|| Error::Decode("not an AMR-NB file".into()))?;
        let secs = ms.div_ceil(1000).max(1);
        let params = [("target", device_id.to_string()), ("target_type", to.target_type().into()), ("duration", secs.to_string())];
        let v = self.upload("userchat/sendvoice", &params, amr).await?;
        Ok(v.get("voice_key").and_then(Value::as_str).unwrap_or_default().to_string())
    }

    /// Send a picture, a JPEG file (`rd/m.java#c`; the phone app's are at most 1152 pixels a side).
    /// Returns the server's answer (`image_key` and so on).
    pub async fn send_image(&self, device_id: &str, to: ChatTarget, jpeg: &[u8]) -> Result<Value> {
        if image_mime(jpeg) != Some("image/jpeg") {
            return Err(Error::Decode("not a JPEG file".into()));
        }
        let params = [("target", device_id.to_string()), ("target_type", to.target_type().into()), ("image_format", "jpg".into())];
        self.upload("userchat/sendimage", &params, jpeg).await
    }

    /// A POST whose body is a file, encrypted with the request's key.
    async fn upload(&self, path: &str, params: &[(&str, String)], file: &[u8]) -> Result<Value> {
        if self.state.session.is_none() {
            return Err(Error::NotLoggedIn);
        }
        let mut r = self.upload_once(path, params, file).await;
        if matches!(r, Err(Error::Api { code: 80, .. })) {
            r = self.upload_once(path, params, file).await;
        }
        r
    }

    async fn upload_once(&self, path: &str, params: &[(&str, String)], file: &[u8]) -> Result<Value> {
        let (keys, status, body) = self.exchange(path, Method::Post, params, false, Some(file)).await?;
        self.read_json(&keys, status, &String::from_utf8_lossy(&body))
    }

    /// Download a voice message (`voice_key` of a chat message) as an AMR-NB file.
    pub async fn fetch_voice(&self, voice_key: &str) -> Result<Vec<u8>> {
        let params = [("voice_key", voice_key.to_string()), ("is_fun_voice", "0".into())];
        self.fetch_file("userchat/fetchvoice", &params, |b| b.starts_with(AMR_MAGIC)).await
    }

    /// Download a picture of the chat (`image_key` or `small_image_key` of a message; `qf/g.java`).
    /// The file is what the sender uploaded, a JPEG so far.
    pub async fn fetch_image(&self, image_key: &str) -> Result<Vec<u8>> {
        let params = [("image_key", image_key.to_string())];
        self.fetch_file("userchat/fetchimage", &params, |b| image_mime(b).is_some()).await
    }

    /// A file of the chat: the body is the file, encrypted with the request's key like an upload.
    /// `is_plain` recognises a file that came unencrypted.
    async fn fetch_file(&self, path: &str, params: &[(&str, String)], is_plain: fn(&[u8]) -> bool) -> Result<Vec<u8>> {
        if self.state.session.is_none() {
            return Err(Error::NotLoggedIn);
        }
        let mut r = self.fetch_file_once(path, params, is_plain).await;
        if matches!(r, Err(Error::Api { code: 80, .. })) {
            r = self.fetch_file_once(path, params, is_plain).await;
        }
        r
    }

    async fn fetch_file_once(&self, path: &str, params: &[(&str, String)], is_plain: fn(&[u8]) -> bool) -> Result<Vec<u8>> {
        let (keys, status, body) = self.exchange(path, Method::Get, params, false, None).await?;
        if is_plain(&body) {
            return Ok(body);
        }
        // An error comes back as JSON.
        if body.first() == Some(&b'{') && serde_json::from_slice::<Value>(&body).is_ok() {
            self.read_json(&keys, status, &String::from_utf8_lossy(&body))?;
            return Err(Error::Decode(format!("{path}: no file in the answer")));
        }
        crypto::decrypt_bytes(&keys, &body).ok_or_else(|| Error::Decode(format!("HTTP {status}: {} bytes that do not decrypt", body.len())))
    }

    /// Download a public file a message points to (the picture of a sticker, `bitmap_url`). No token is sent.
    pub async fn fetch_url(&self, url: &str) -> Result<Vec<u8>> {
        if !url.starts_with("https://") {
            return Err(Error::Decode("not an https address".into()));
        }
        let resp = self.http.get(url).send().await?.error_for_status()?;
        Ok(resp.bytes().await?.to_vec())
    }
}

/// The type of a picture file, from its first bytes.
pub fn image_mime(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(b"GIF8") {
        Some("image/gif")
    } else if b.len() > 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Who a chat message goes to (`target_type`; `pd/c.java#d`, `pd/h.java#d`). The target is the
/// watch's device id either way, since that is also the id of its family group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatTarget {
    /// The watch alone: the message comes back with `private_msg` 1.
    Direct,
    /// The family group of the watch: everybody in it gets the message.
    Group,
}

impl ChatTarget {
    fn target_type(self) -> &'static str {
        match self {
            // The kind of contact the target is: 2 = a watch, 1 = a person with the app (`td/e.java`).
            // With 1 and a watch's id the server answers error 2 (seen 2026-12-26).
            ChatTarget::Direct => "2",
            ChatTarget::Group => "0",
        }
    }
}

pub const AMR_MAGIC: &[u8] = b"#!AMR\n";

/// Length of an AMR-NB file in milliseconds (20 ms per frame), or `None` if it is not one.
pub fn amr_duration_ms(amr: &[u8]) -> Option<u64> {
    // Frame body sizes by frame type: the eight bit rates, SID, then unused types and "no data".
    const SIZES: [usize; 16] = [12, 13, 15, 17, 19, 20, 26, 31, 5, 0, 0, 0, 0, 0, 0, 0];
    let mut rest = amr.strip_prefix(AMR_MAGIC)?;
    let mut frames = 0u64;
    while let Some(&toc) = rest.first() {
        let n = 1 + SIZES[usize::from(toc >> 3) & 15];
        if rest.len() < n {
            return None;
        }
        rest = &rest[n..];
        frames += 1;
    }
    (frames > 0).then_some(frames * 20)
}
