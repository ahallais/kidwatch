# 360 Kids Watch / Botslab E3 Pro: cloud API notes

Source: **Safety Watch 3.3.4.1777** (`com.qihoo.kids.watch.intl`, Play Store), decompiled with jadx 1.5.7.
It started as static analysis; what was later checked against the real servers is marked ✔ or dated
("Live checks, 2026-12-22", "Calls", "Chat media, checked live", "Call codecs"). Where a dated section and an older
line disagree, the dated section is right. First live check, 2026-12-15 (no account):
`login/postIndex` with our encryption and a fake number `+33 000000000` → `errcode 2` "Request parameter error" on **both** servers,
while the same request with a garbage `p` → `errcode 1` "login expired". So the servers **decrypt our requests** (key derivation, AES, envelope OK).
Not yet confirmed: response decryption (all answers so far were plain JSON).
Confidence: ✅ read directly from code · 🟡 inferred · ❓ guess

## Live checks, 2026-12-22 (account +84, one watch, firmware W322PO_1.0.920000)
* The account is on the **global** server. The EU server answers `errcode 2605` (wrong number or password) for it.
* Responses were all plain JSON. Numbers come as numbers or as strings (`"device_type":"920"`, `"gender":"0"`).
* `login/postIndex` also returns `video_call_id`, `user_lang`, `time_zone`.
* `kids/lastpos`: `locate_time` is in **seconds**; there is also `label` (full address) and `postal_code`.
* `kids/historypos` accepts `info_date` as `yyyy-MM-dd` and as `yyyyMMdd` (both gave an empty list: no track yet).
* `kids/currentpos` → `errcode 11` when the watch is off or has no network.
* `kids/sportinfo` → `step, target_step, last_time, history_step[]{info_date (s), step}`.
* `group/query` → `group_list[]{group_id (= device_id), group_name, group_icon, owner_id, is_owner, member_num, cor_name}`; no member list.
* ✔ `groupmember/query` (`group_id` = device id) → `group_member[]{group_id, member_id, member_name, member_icon, member_type, status}`:
  the people the watch has as contacts (`member_type` 1, `member_id` = qid) and the watch itself (2, device id). Seen 2026-12-26.
* ✔ `family/query` (`device_id`) → `member_list[]{id, qid, cor_name, country_code, phone_number, icon, icon_url, member_group, update_time}`
  (the same people, with phone numbers), `device_group[]`, and the pending `follow_request[]`, `friend_request[]`, `request_friend[]`. Seen 2026-12-26.
* A message to one person alone: `target` = qid, `target_type` 1 (`td/e.java`). ✔ For a family member who is not one of
  the account's own contacts the server answers error 2 (2026-12-26). Own contacts: `usercontact/query` →
  `friend_list[]{f_uid, f_type, f_name, f_state, …}` (✔ here: only the watch, `f_type` 2, `f_state` 1); `groupmember/memberinfo`
  gives the same card for a member, with `f_state` 0 for a non-contact. ✔ A request with `usercontact/add`
  (`f_country_code`, `f_number`, `note`, as the phone app sends them) got HTTP 500 twice (2026-12-26). The apps
  therefore offer no message to a person; they only show the watch's contact list (`family/query`).
* ✔ `parents/sendMessage` with `target_type=1, target_id=<qid>` (call signalling to a person) is accepted (errcode 100);
  no answer came back from the person's side in 25 s, so the phone app seems to ignore it (2026-12-26).
* `userchat/sendphrase target=<device_id> target_type=2 content=…` → `{msg_id}` (type 1 gets error 2, see "Chat media"). It comes back from `parents/getmsg` as
  `business_type 29, private_msg 1, sender_id=<our qid>, receiver_id=<device_id>, text, push_time (ms), msg_id (ms)`.
* `subscribed/allmessage` → `message_list[]{message_title, message_des, push_time, sender_id, sender_name, business_type 1000}`.
* The watch reports `a_video_call_type: 360cloud_agora_zx307` (Agora video calls).
* Not tried on that day: `remotecontrol/buzzing`, a `currentpos` that succeeds. Messages coming from the watch were
  seen later (see "Chat media").

## Servers ✅

| Region | Base URL | Selected when |
|---|---|---|
| EU (`eu1`) | `https://m.kidswatch-eu.com/v2/` | region flag = `"region"`; all built-in region entries (incl. FR) list host `m.kidswatch-eu.com` |
| Global | `https://api.kidswatch-sg.com/v2/` | otherwise (this build hard-sets `"global"` in `WatchApplication`) |

🟡 For a French account the EU host is the likely one. The client tries the configured region and lets you switch.

Time sync: `GET {host}/query_date` (no `v2/`). A response with `errcode 80` carries the server `time` (ms) → store the offset and retry.

## Request envelope ✅
(`com.qihoo.kids.watch.lib.core.net.b`, `ug.l`, `ug.h`, `cd.a#c`, `r5.h#j/k/l`)

Each request starts from a params map:

```
<endpoint params…>
ts   = now_ms + server_offset
seed = md5(<32 random UPPERCASE hex chars>)     (lowercase hex)
m2   = devid                                    (see Device id)
```

Then it is turned into the wire params:

```
token = session.token or ""
seed  = seed
id    = md5(devid)
ts    = ts
p     = base64( AES-CBC-PKCS5( key, iv, urlencode(params) ) )   # Base64 NO_WRAP
```

* `urlencode(params)` is `k=URLEncoder.encode(v)` joined with `&` in HashMap order. The server decodes it as a query string, so order doesn't matter 🟡. Note that Java's URLEncoder turns spaces into `+`.
* **GET** (mode 0, e.g. `login/postIndex`, `kids/lastpos`): all five go in the query string.
* **POST** (mode 1, the default): `token, seed, id, ts` go in the query string, `p` in the form-urlencoded body.
* Headers: `User-Agent: KidsV2-Android-3.3.4` (`PosifeV2-…` for region builds), `Accept-Language: fr_FR` (`lang_COUNTRY`).

### Key derivation ✅
`md5()` = lowercase hex. `cat(…)` = **sort the strings lexicographically, then concatenate** (`f5.a.c`).
The AES key is the **32 ASCII bytes** of an md5 hex string, so this is AES-256. The IV is 16 ASCII bytes.

Not logged in (`token` empty), with `id = md5(devid)`:
```
key = md5( cat( seed, md5(id[9:25]),  md5(ts) ) )
iv  = md5( cat( md5(seed), md5(id[16:25]), md5(ts) ) )[9:25]
```
Logged in:
```
key = md5( cat( seed, token, secret, md5(qid), md5(ts) ) )
iv  = md5( cat( md5(seed), md5(secret), md5(qid), md5(ts) ) )[9:25]
```
`loginV2/captcha`, `loginV2/emailCaptcha`, `loginV2/postEmailCode` (register/reset only) add the extra element
`"e1da8daa1a256165e30118ea144f6795"` to both `cat()` lists (`cg.b#c`).

### Response ✅
If the body starts with `{` and ends with `}`, it is plain JSON. Otherwise it is `base64` → AES-CBC decrypt with the **same key/iv as the request**.
Every response has `errcode` (100 = OK), `errmsg`, `time`.
* `80` → clock skew; `time` = server ms.
* `1` → token invalid / logged out. `8` → device does not exist. `3` → device id invalid.

### Device id ✅
`devid = md5(IMEI + ANDROID_ID + SERIAL)` (falls back to `360_DEFAULT_IMEI` / `0000000000000000`).
For us: a random 32-hex string, generated once and **persisted**. The session token is probably bound to it 🟡.

## Login ✅
`GET login/postIndex`
```
country_code = "+33"            (format from built-in region list, e.g. "+33")
phone_number = "612345678"
password     = md5(password)
time_zone    = "Europe/Paris"   (TimeZone.getDefault().getID())
user_lang    = "fr_FR"
```
Response (`LoginUserInfo`): `qid, token, secret, nick_name, phone_number, country_code, login_email, avatar_url, video_call_id`.
The app requires a password of at least 6 characters. Login is by **phone number + password**. Email is only used for verification codes.
`GET parents/logout  qid=…`

## Main endpoints (all POST unless noted)
| Endpoint | Params | Response |
|---|---|---|
| `parents/kids` | – | `kids_list[]` DeviceBean: `device_id, nickname, icon_url, imei, pn (phone), ver, device_type, gender, birthday, cloud_conf{ability{a_*}, state{s_*}}` |
| `kids/getinfo` | device_id | DeviceBean |
| `kids/lastpos` (GET) | device_id | `device_pos[]` TrackBean |
| `kids/currentpos` (GET) | device_id | ack only. Asks the watch to locate now; the result arrives by push 🟡, so poll `lastpos` |
| `kids/continuouspos` (GET) | device_id, high_freq | high-frequency tracking mode |
| `kids/historypos` | device_id, info_date (❓ `yyyy-MM-dd` or `yyyyMMdd`) | `history_pos[]` TrackBean |
| `kids/geocode` | device_id, lat, lng, rad=0 | address |
| `kids/sportinfo` | device_id | steps today |
| `kids/weekstep` | device_id | weekly steps |
| `kids/version` | device_id | latest firmware **available**: `{version, log, timestamp}`. Installed = DeviceBean `ver` |
| `settings/ota/updatestate` | device_id, state=1/0 | auto firmware update on/off (`s_ota`, needs `a_ota`=1) |
| `settings/ota/update` | device_id, switch=1/0 | update over Wi-Fi only (`s_ota_wifionly`, needs `a_ota_wifi`=1) |
| `remotecontrol/buzzing` | device_id, is_on=1, time=30 | make the watch ring (find my watch) |
| `remotecontrol/monitor` | device_id, phone_number | the watch silently calls that number back ("listen in") |
| `remotecontrol/restart` / `shutdown` | device_id | |
| `remotecontrol/wifilist` | device_id | Wi-Fi networks in range of the watch: `wifi_list[]{ssid, mac, signal}` |
| `settings/wifi/query` | device_id | Wi-Fi networks **saved** on the watch: `wifi_list[]{id, ssid, password, security_type, state}`. `state` unread by the app, maybe "connected" ❓ |
| `settings/wifi/add` / `update` / `delete` | device_id, ssid, password, security_type (`OPEN`) / + id / id | manage saved networks |
| `group/query` | – | `group_list[]` GroupBean: `group_id, group_name, group_devices[], group_members[]` |
| `parents/getmsg` | msg_id (always 0, see "Chat media"; the phone app sends its last seen id), length=100, msg_type="27,28,29,37,38,39" | `msg_list[]` (raw JSON, PushChatMsgBean-like) |
| `subscribed/allmessage` | msg_id, length | channel/system messages |
| `userchat/sendphrase` | target=device_id, target_type (0 = its family group, 2 = the watch alone), content | send a text (comes back as `business_type` 29) |
| `userchat/sendemoticon` | target, target_type, emoticon_id (1001 to 1024 for this watch) | send a sticker (27) |
| `userchat/sendvoice` / `sendimage` | target, target_type, duration (s) / image_format=jpg; the file is the body | send a voice message (28) / a picture (37) |
| `userchat/fetchvoice` (GET) | voice_key, is_fun_voice=0 | the AMR-NB file, in clear |
| `userchat/fetchimage` (GET) | image_key | the JPEG file |
| `parents/sendMessage` | business_type=10001, offline=1, expire_time=4320, target_type=2, target_id=device_id, content | call signalling, see "Calls" |

All 169 endpoints with their parameters: `endpoints_raw.txt` (regenerate with `tools/gen_openapi.sh`).
Paths can have 3 segments (`settings/<feature>/<action>`, `appstore/app/*`): alarm, autoanswer, batterylow, cloudphoto, dial, flowlimit, makefriend, mute, ota, pet, power, replyphrase, ring, safezone, schoolmode, shutdown, timezone, wifi.
No endpoint returns the watch's IP address.

### TrackBean ✅
`lat, lng` (🟡 WGS-84 outside China), `rad` (accuracy in m), `locate_time` (ms), `addr, poi, city`, `b_r` (**battery %**),
`step`, `locate_status`, `device_state`, `is_indoor`, `floor`, `building_id`, `c_t`, `g_c`.

### Message / push types ✅ (`vi/i.java`)
`business_type` 310 → position update (PushTrackBean). Chat (✔ live): 27 sticker, 28 voice, 29 text, 37 picture; 38, 39 not seen.
40 → nearby Wi-Fi scan (push only). 10001 → call signalling.
100/1000 → service messages. 101 → "watch did not respond". 103 → "device too hot" (video call).
Chat fields: `sender_id, sender_name, receiver_id, group_id, private_msg, content/text, voice_key, voice_length, image_key, msg_id, push_time`.

## Calls (vendor 8, `a_video_call_type = 360cloud_agora_zx307`)
Details: `calls-signalling.md` and `calls-media.md` (static analysis). Checked live: the ✔ items.

* Media is **Agora RTC 4.6.3**, reached through Qihoo's "livecloud" wrapper. Channel name = signalling `room_id`.
  Our uid = int `"1" + login video_call_id`; the watch's = int `"2" + device video_call_id`. Live broadcasting profile, both broadcasters.
* ✔ App id and token: `GET https://iotbear.live.360.cn/stream/roomPubrtc` (`room_id, uid, vendor=agora` + `app_name=kid_video_TOMICO, sid, ts, ostype, ver, platform`),
  header `Authorization: appKey:SHA1(path + "\n" + sign + "\n" + usign)` with a literal backslash-n. Returns `data.pubrtc.{appId, token}` and `data.room.heartbeat_duration` (10 s).
  `POST /room/join` after joining and `POST /room/userHeartbeat` during the call are bookkeeping.
* Signalling: `POST parents/sendMessage` with `business_type=10001, offline=1, expire_time=4320, target_type=2, target_id=<device_id>, content=base64(json)`.
  JSON: `cmd` (11 invite, 12 answer, 15 hang up), `from_uid, from_id, to_uid, room_id, msg_id, talk_type` (0 voice, 1 video, 3 monitor), `vendor_id` 8, `reason`
  (1501 normal, 1502 declined, 1503 cancelled, 1505 busy, 1506 error, 1508 no answer). Answer `errcode 11` when the watch is offline.
* The caller joins the channel right after sending the invite. No signalling during the call; the end is cmd 15 or the peer leaving the channel.
* ✔ The phone app receives signalling by FCM push, but **`parents/getmsg` with `msg_type=10001` returns it too** (with `msg_id` 0 only: see "Chat media").
  A real invite from the watch: `{"cmd":11,"from_uid":"2<W>","room_id":"<device_id>_<seconds>","msg_id":"…","to_uid":"1<V>","from_id":"<device_id>","vendor_id":"8","talk_type":1}`
  (numbers as strings), wrapped as `{business_type:"10001", content, msg_id, push_time, sender_id, talk_type, notify_content}`.
* This watch has `a_voice_call=0`: the phone app offers no voice call for it.
* ✔ 2026-12-25: complete video calls on the Portal (Android, Agora 4.6.3), from the watch and to the watch, with
  picture and sound. The watch's answer (cmd 12) is in `parents/getmsg` about 6 s after the invite; its invites use
  `room_id = <device_id>_<seconds>`. On Windows: see "Call codecs".

## Not covered yet
* Push channel: the app gets real-time pushes through FCM. Not reproduced → we poll `parents/getmsg` (chat and call signalling).
* Calls with watches of the other vendors (Zego, Juphoon/JusTalk `libmtc.so`, the other Agora variants).
* Nearby Wi-Fi (tried 2026-12-24 with the watch online: the request answers errcode 100 with a `seq` and an empty list, a repeat within a few seconds gets `seq 0`, and **the answer never shows up in `parents/getmsg`** with `msg_type=40` nor any other type: it is delivered by FCM only, `encrypt_content` in `MyFirebaseMessagingService`): `remotecontrol/wifilist device_id` → `{seq, wifi_list}`; the scan
  itself comes back as a push of `business_type 40` (`SafeWifiPushBean`: `content` = `{seq, wifi_list[]{ssid, mac, signal}}`),
  which `kidwatch-cli wifi-scan` looks for with `parents/getmsg msg_type=40`. Errcode 11 when the watch is offline.
* Voice messages (`rd/m.java#e`, `kc/a.java#l`; implemented on 2026-12-24, ❓ sending not confirmed here; fetching is ✔, see "Chat media"):
  * Send: `POST userchat/sendvoice?token=…&seed=…&id=…&ts=…&p=…`, `p` = the usual encrypted parameters
    (`target=<device_id>, target_type=2, duration=<seconds>` + ts, seed, m2). Body (`application/octet-stream`) = the
    `.amr` file, AES-CBC/PKCS5 with that request's key and IV, raw bytes. Answer: `{voice_key}`.
  * Fetch: `GET userchat/fetchvoice` (`voice_key, is_fun_voice`); ✔ the body is the file in clear.
  * Format (`f9/u.java`): MediaRecorder AMR_NB container and codec, mono, 8000 Hz, 5150 bit/s. Duration is in seconds;
    the bubble width formula `(d-1)/14` suggests a 15 s maximum.

## Chat media, checked live on 2026-12-25
* ✔ `parents/getmsg` answers messages **only with `msg_id=0`**: the newest `length` ones, oldest first (12 chat messages
  kept on 2026-12-25, going back two days). With any other `msg_id` (1, -1, an id of the list, one below the newest,
  a future one; chat types and 10001 alike) the list is empty, also when newer messages exist. So the client always
  asks with 0 and drops what it already has. Before this, the apps got nothing after their first fetch.
* `private_msg`: 1 = sent to one person (what `userchat/sendphrase target_type=2` to a watch makes), 0 = sent to the watch's family
  group (`receiver_id` = `group_id` = device id). The apps label the two as Direct and Group.
* `business_type` 28 = voice (`voice_key, voice_length`), 37 = picture (`image_key` …`_big`, `small_image_key` …`_small`,
  `image_width/height`, `small_image_width/height`, `image_format`), 27 = sticker (`bitmap_id, bitmap_name, bitmap_url`,
  a public PNG), 29 = text.
* ✔ `GET userchat/fetchvoice` (`voice_key, is_fun_voice=0`) answers the AMR-NB file in clear.
* ✔ `GET userchat/fetchimage` (`image_key`; `qf/g.java`) answers the JPEG (the client accepts it in clear or encrypted with the request key); both keys work
  (small 105×140, big 864×1152 for one photo).
* Sending, from the phone app's code (`pd/c.java`, `pd/h.java`, `rd/m.java`; ❓ only `sendphrase` was tried live, see the types below):
  `target_type` 0 = the family group (`target` = group id = device id), 4 = a custom group; for one contact it is
  the contact's kind: **2 = a watch** (`target` = device id), 1 = a person with the app (`target` = qid; `td/e.java`).
  ✔ 2026-12-26: `sendphrase` to the watch with type 1 answers error 2, with type 2 it is sent.
  `userchat/sendemoticon` (`target, target_type, emoticon_id`), `userchat/sendimage` (upload like `sendvoice`, with
  `image_format=jpg`). This watch has `a_emoticon_type 3`: the sticker set `emoji_default`, ids 1001 to 1024.


## Call codecs, from the Portal's Agora log (2026-12-25)
* ✔ The watch publishes **G.722 audio** (`RemoteAudioTrackImpl::attach … codec: 9`) and **H.264 video** 240×240
  (`codecType:2`). The Android side matches it with `setAudioProfile(6)`.
* ✔ 2026-12-26, Windows with Agora's **native** Windows SDK 4.6.2, set up like `Calls.kt` (audio profile 6, live
  broadcasting, broadcaster, 240×240 at 10 fps, bitrate 200 / min 100, `che.hardware_encoding` 1,
  `che.video.maxVideoPayload` 1200): complete video calls to the watch, picture and sound both ways. The PC sends
  H.264 240×240 (`codecType` 2) and G.722 (`internalCodec` 9). Hardware and software encoder both work.
* ✘ Windows with the Agora **web** SDK 4.25.0 (removed on 2026-12-26): the PC saw and heard the watch and the watch
  heard the PC, but the watch showed its waiting picture (a paper plane) instead of the PC's camera. Ruled out:
  capture and loss (H.264 240×240 at 10 fps, 0 % lost), key frames (forced when the watch joined and every 2 s),
  VP8, a second small stream, `rtc` mode instead of `live`. A third participant with the native library received
  and decoded the PC's picture, so the service forwarded it: the watch takes the picture of a native participant
  and not of one that comes through the web gateway. Why is not known; nobody has seen inside the watch.
  The notes below are from the web SDK's time.
* Windows (Agora web SDK 4.25.0), first attempts: a call connected but with a black picture and no sound on both sides.
  * The web SDK keeps Opus only (`filterAudioCodec:["opus"]` in `establish`), so `createClient({audioCodec:"g722"})`
    alone falls back to Opus; the vendored file was changed to `["opus","g722"]`. ✔ With that the PC sends G.722 and
    H.264 240×240 without loss (`call.log`, `outAudio.codecType` "G722").
  * One call logged on 2026-12-26: invite at 00:49:58 UTC, cmd 12 at 00:50:04, the watch enters the channel and
    publishes its audio at 00:50:12, the PC subscribes and **leaves 20 ms later**; no hang-up from the watch, no
    error, no connection loss in the log. What made the PC leave is not known (the user's Hang up, or the app);
    the log now records the reason of every call end.
  * `call.log`: `%APPDATA%\fr.hallais.kidwatch\call.log`, written by the page and, now, by the native call code.
