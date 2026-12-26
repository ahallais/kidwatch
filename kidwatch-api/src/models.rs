//! Response models. Field names come from the app's Gson annotations (see `re/NOTES.md`).
//! Everything is `Option`/defaulted, and numbers may arrive as strings (`"920"`), so be lenient.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Accepts a number, a string or null for an optional number or string field.
pub(crate) trait Lenient: Sized {
    fn from_value(v: Value) -> Option<Self>;
}
impl Lenient for i64 {
    fn from_value(v: Value) -> Option<Self> {
        match v {
            Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
            Value::String(s) => s.trim().parse().ok(),
            Value::Bool(b) => Some(b as i64),
            _ => None,
        }
    }
}
impl Lenient for String {
    fn from_value(v: Value) -> Option<Self> {
        match v {
            Value::String(s) => Some(s),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }
}
fn lenient<'de, D: serde::Deserializer<'de>, T: Lenient>(d: D) -> Result<Option<T>, D::Error> {
    Ok(T::from_value(Value::deserialize(d)?))
}

/// `errcode` value meaning success.
pub const OK: i64 = 100;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Envelope {
    #[serde(default = "minus_one")]
    pub errcode: i64,
    #[serde(default)]
    pub errmsg: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub time: Option<i64>,
}
fn minus_one() -> i64 {
    -1
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Session {
    pub qid: String,
    pub token: String,
    pub secret: String,
    #[serde(default, deserialize_with = "lenient")]
    pub nick_name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub phone_number: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub country_code: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub login_email: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub avatar_url: Option<String>,
    /// Number our media user id is made of (calls).
    #[serde(default, deserialize_with = "lenient")]
    pub video_call_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Device {
    pub device_id: String,
    #[serde(default, deserialize_with = "lenient")]
    pub nickname: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub icon_url: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub imei: Option<String>,
    /// The watch's own phone number.
    #[serde(default, deserialize_with = "lenient")]
    pub pn: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub ver: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub device_type: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub gender: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub birthday: Option<i64>,
    /// Number the watch's media user id is made of (calls).
    #[serde(default, deserialize_with = "lenient")]
    pub video_call_id: Option<String>,
    /// Capabilities (`ability.a_*`) and settings (`state.s_*`), kept raw.
    #[serde(default)]
    pub cloud_conf: Option<Value>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct DeviceList {
    #[serde(default)]
    pub kids_list: Vec<Device>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Position {
    #[serde(default, deserialize_with = "lenient")]
    pub device_id: Option<String>,
    pub lat: f64,
    pub lng: f64,
    /// Accuracy radius, metres.
    #[serde(default, deserialize_with = "lenient")]
    pub rad: Option<i64>,
    /// Milliseconds since the epoch (the server sends seconds; see `Position::normalize`).
    #[serde(default, deserialize_with = "lenient")]
    pub locate_time: Option<i64>,
    /// Full address, when the server has one.
    #[serde(default, deserialize_with = "lenient")]
    pub label: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub addr: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub poi: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub city: Option<String>,
    /// Battery, percent.
    #[serde(default, rename = "b_r", deserialize_with = "lenient")]
    pub battery: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub step: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub locate_status: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub device_state: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub is_indoor: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub floor: Option<String>,
}

impl Position {
    /// `locate_time` comes in seconds from `lastpos`; make it milliseconds like every other time.
    pub fn normalize(mut self) -> Self {
        if let Some(t) = self.locate_time {
            if t < 100_000_000_000 {
                self.locate_time = Some(t * 1000);
            }
        }
        self
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct LastPos {
    #[serde(default)]
    pub device_pos: Vec<Position>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct HistoryPos {
    #[serde(default)]
    pub history_pos: Vec<Position>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Group {
    pub group_id: String,
    #[serde(default, deserialize_with = "lenient")]
    pub group_name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub group_icon: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub owner_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub member_num: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct GroupList {
    #[serde(default)]
    pub group_list: Vec<Group>,
}

/// A person in a watch's contact list (`family/query`).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Contact {
    /// The name the watch shows.
    #[serde(default, deserialize_with = "lenient")]
    pub cor_name: Option<String>,
    /// With its plus sign, e.g. `+84`.
    #[serde(default, deserialize_with = "lenient")]
    pub country_code: Option<String>,
    /// Without the country code.
    #[serde(default, deserialize_with = "lenient")]
    pub phone_number: Option<String>,
    /// The person's account id, when they have one.
    #[serde(default, deserialize_with = "lenient")]
    pub qid: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ContactList {
    #[serde(default)]
    pub member_list: Vec<Contact>,
}

/// Messages are polymorphic (`business_type`); kept as raw JSON plus the common fields.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Message {
    #[serde(default, deserialize_with = "lenient")]
    pub msg_id: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub msg_type: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub business_type: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub push_time: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub sender_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub sender_name: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub group_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub receiver_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub content: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub text: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub notify_title: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub notify_content: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub voice_key: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub voice_length: Option<i64>,
    #[serde(default, deserialize_with = "lenient")]
    pub image_key: Option<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct MessageList {
    #[serde(default)]
    pub msg_list: Vec<Message>,
}
