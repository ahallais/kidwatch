# Video / voice call SIGNALLING — Safety Watch 3.3.4, vendorId 8 (`360cloud_agora_zx307`)

Static analysis, written before any live call. Paths relative to `re/src/sources`.
**Checked live since (see `NOTES.md`, "Calls"):** `parents/getmsg` with `msg_type=10001` and `msg_id=0` does return the
watch's signalling (invites, answers, hang-ups), so no FCM is needed; complete calls work on the Portal. Where this
file says "FCM only" or "push only", that describes the phone app, not a limit of the server.
Confidence: ✅ read from code · 🟡 inferred · ❓ unknown / must be tested live.

## 0. TL;DR

* Signalling = tiny JSON (`VideoCallMsgBean`) base64'd into `content` of **HTTP `parents/sendMessage`** (business_type 10001). Only **3 commands** exist for vendor 8: **11 = call/invite, 12 = answer, 15 = hangup** (with a `reason` 1501..1510). No ringing, no heartbeat, no token fetch.
* Watch → parent messages arrive **only by FCM push** (data key `encrypt_content`, RC4 with key `md5(token)`), dispatched on `business_type` 10001. The app has **no own long connection** for signalling and **no polling** for call messages (`parents/getmsg` is polled only for msg_type `27,28,29,37,38,39`).
* The **caller joins the media room before the callee answers** (right after sending cmd 11). So an outgoing call can work without receiving any push: "remote user joined the channel" ≈ answered, "remote user offline" ≈ hung up.
* Room id = `"1"+V+"_"+<ms timestamp>`; our media uid = `"1"+V`; watch media uid = `"2"+W`.

## 1. VideoCallMsgBean JSON ✅
`com/qihoo/kids/watch/lib/qhvc/core/VideoCallMsgBean.java:11-49,148-150` — `toString()` = `new Gson().toJson(this)` (default Gson: null strings omitted, ints always written, transient fields not serialised).

| JSON key | type | Java field | notes |
|---|---|---|---|
| `cmd` | int | cmd | 11 / 12 / 15 (vendor 1,3..9) |
| `from_uid` | string | from | sender's **media uid** (prefixed video_call_id) |
| `from_id` | string | fromId | sender's **account id**: parent qid, or (🟡) watch device_id |
| `msg_id` | long | msgId | `Calendar.getInstance().getTimeInMillis()` at creation (local clock, ms); new for every message |
| `reason` | int | reason | 0 except for cmd 15 |
| `room_id` | string | roomId | same for the whole call |
| `talk_type` | int | talkType | 0 voice, 1 video, 3 monitor |
| `to_uid` | string | to | recipient's media uid |
| `vendor_id` | int | vendorId | 8 |

NOT serialised (transient, lines 47-49): `callType` (default 2; 1 = I am caller, 2 = I am callee), `remoteUserId` (HTTP `target_id`), `sessId` (only set to "0" for the vendor-12 "switch watch camera" cmd 101, `bh/c.java` end of onClick; irrelevant for vendor 8).

Example (outgoing invite):
```json
{"cmd":11,"from_uid":"1<V>","from_id":"<Q>","msg_id":1766400000456,"reason":0,"room_id":"1<V>_1766400000123","talk_type":1,"to_uid":"2<W>","vendor_id":8}
```
Key order irrelevant (Gson). An incoming message is only accepted if `room_id`, `from_id`, `to_uid` are all non-empty (`zg/x.java:71-73`).

### cmd values ✅ (`zg/x.java` A()=11 :75, z()=12 :423, B()=15 :79; `zg/k.java`/`zg/l.java` don't override them)
| cmd | meaning |
|---|---|
| 11 | call / invite (`isCallCmd`, `zg/a0.java:149-162`) |
| 12 | answer / accept |
| 15 | hangup (also reject, cancel, busy, timeout — distinguished by `reason`) |
| 101 | "switch watch camera", only built with vendor_id 12 → `userchat/videonotice` (`bh/c.java`); not for vendor 8 |
Old-protocol vendors 11,13-16 use 7 = call, 23 = busy etc. via `remotecontrol/videonotice` — not applicable.
There is no ringing / heartbeat / keepalive cmd anywhere in `zg/*`.

### talk_type ✅ (`f5/a.java:428-437` e(), `:181-200` J(); `qg/a.java:193-199`)
0 = voice call (needs ability `a_voice_call`==1 → **not available on this watch**), 1 = video call (needs `a_video_call`==1), 3 = video monitor (needs `a_video_monitor`==1; caller mutes own audio + video, `zg/x.java:332-339`, `zg/s.java` end). No value 2.

### reason (cmd 15) ✅
| reason | sent when | evidence |
|---|---|---|
| 0 | send of a signalling HTTP request failed → `yg.b` event → hangup | `ae/d.java:107-111`, `VideoCallActivity.java:553-557` |
| 1501 | normal hangup of an established call (close button / back key); also logged locally when remote left channel normally | `bh/c.java` btn_close, `VideoCallActivity.java:490`, `zg/m.java` onUserOffline |
| 1502 | callee declines | `VideoCallActivity.java:513` |
| 1503 | caller cancels before answer (`end_call` button) | `VideoCallActivity.java:497` |
| 1504 | remote dropped (media onUserOffline reason==1) — local only, not sent | `zg/m.java` |
| 1505 | busy (callee already in another room) | `zg/a0.java:291-305` |
| 1506 | media engine error 3601 ("call failed") | `zg/m.java` onError |
| 1507 | peer too hot (received only; toast) | `androidx/emoji2/text/i.java:72` |
| 1508 | no answer timeout (45 s) | `zg/w.java`, `zg/x.java:136-138` |
| 1509 | peer "danger"/too hot (received only) | `androidx/emoji2/text/i.java:83` |
| 1510 | media connection lost — local only | `zg/m.java` onConnectionLost |
Local call-log mapping of reasons: `com/bumptech/glide/g.java:87-180` (G()).

## 2. Identities ✅
`wg/b.java:21-29` `a(id, isJuphoon, isParent)`: non-juphoon → parent `"1"+id`, watch `"2"+id` (`AlarmDetailBean.ALARM_RING_ID_2 = "2"`, `AlarmDetailBean.java:12`). (`"360kid0"/"360kid1"` only for vendor 12.)
`ue/b.java:45-49,168-171`: `new ue.b(obj, 10, obj2)` → `.f12169f = obj` (media uid), `.h() = obj2` (account id).
* self = `qg/a.java:38-45`: uid `"1"+LoginUserInfo.video_call_id`, id = qid.
* watch = `f5/a.java:~230`: uid `"2"+DeviceBean.video_call_id`, id = device_id.

For parent qid **Q**, parent video_call_id **V**, watch device_id **D**, watch video_call_id **W**, T0 = ms timestamp when the call is started:

| value | outgoing (parent→watch) |
|---|---|
| `from_uid` | `"1"+V` |
| `from_id` | `Q` |
| `to_uid` | `"2"+W` |
| HTTP `target_id` (= remoteUserId) | `D` |
| `room_id` | `"1"+V+"_"+T0` (`wg/b.java:63`) |
| `msg_id` | fresh ms timestamp per message (note: the invite actually sent has a NEW msg_id ≠ T0, room_id keeps T0; `zg/x.java:215`) |
| `vendor_id` | 8 |
| sessId | unused (null) |

Incoming (watch→parent) 🟡 by symmetry: `from_uid="2"+W`, `from_id=D`, `to_uid="1"+V`, `room_id` chosen by watch (probably `"2"+W+"_"+ts`). Evidence that `from_id` is the device id: `w8/d.java:72,201-203` uses `getFromId()` as device id (lookup accepts device_id **or** video_call_id, `com/bumptech/glide/g.java:529-541`), and replies go to `target_id = incoming.from_id`, `to_uid = incoming.from_uid` (`zg/x.java:227-228`).

## 3. HTTP: `parents/sendMessage` ✅ (`qg/a.java:58-103`)
POST (default mode), standard envelope (NOTES.md). Params:
```
business_type = "10001"
offline       = "1"
expire_time   = "4320"          (🟡 minutes = 3 days; server-side meaning unknown)
target_type   = "2"             (AlarmDetailBean.ALARM_RING_ID_2)
target_id     = <remoteUserId>  (watch device_id D)
content       = base64_NO_WRAP( utf8( VideoCallMsgBean JSON ) )
```
Response `SendMsgResultBean` (`com/qihoo/kids/watch/lib/core/vcall/SendMsgResultBean.java`) = RetBaseBean (`errcode`,`errmsg`,`time`) + `msg_id` (string; server message id, only used for stats).
Failure handling (`ae/d.java:82-111`): on the FIRST failure for a given room → post `yg.b` → `VideoCallActivity.onMsgEventCancelCall` → `d(0)` (sends cmd 15 reason 0, tears down) and closes after 1 s. For later messages of the same room the request is flagged `f5800r=false` (don't force logout on errcode 1/8, `net/a.java:41`).

Other endpoints:
* `remotecontrol/videonotice` (`user`, `message`) — vendors 11,13-16 only. `userchat/videonotice` (`device_id`, `notice_message`) — vendor 12 only. Not used for vendor 8.
* **No token/room endpoint in the app**: the media credential is computed locally (§7); whatever HTTP the livecloud SDK does itself is the media layer's business.
* `parents/runlog` (`event_id`="video_call_log", `data`="app: android - log: content: <stats json>, data: null") — optional telemetry at call end (`ah/b.java`, `ph/u.java:206`). Can be skipped.
* `parents/setPushId` (POST; `fcm_token`, `miop_id`(null), `manufacturer`, `brand`, `model`, `os_ver`) registers the FCM token (`cg/b.java:574-600`) — this is what makes the server deliver pushes.
* Call log entries (business_type 2002 video / 2003 voice / 2004 monitor, `video_call_state` 11-15 / 21-25) are **local only** (`qg/a.java:182-220`), never sent.

## 4. OUTGOING call sequence (parent → watch), vendor 8 ✅
Code path: `f5/a.java` J(talkType, deviceId) → `wg/b.java` c() → `zg/a0.java` C() → `zg/x.java` I()/H().

Preconditions (`f5/a.java:181-232`): ability check per talk_type (§1), `a_video_call_cmd`==1, `video_call_id` non-empty, type string → vendorId 8.

1. Build local bean: cmd 11, msgId=T0, room_id=`"1"+V+"_"+T0`, callType=1. **Not sent yet.** State reset; `H()` starts a **45 s** no-answer timer (`zg/x.java:136-138`) and opens the call UI.
2. UI → `a0.h()` → **load media engine** with (roomId, uid `"1"+V`, sessionId, options) (`zg/x.java:291-299`, `zg/r.java`).
3. On `onLoadEngineSuccess` (`zg/x.java:322-343`): configure engine, then
   a. **send cmd 11** (`L()` → `M(11,0)`): new msg_id, same room_id, talk_type, reason 0;
   b. if talk_type==3: mute local audio + local video;
   c. **`joinChannel()` immediately** (before the watch answers). Ring-back tone plays locally.
4. Wait for a message with same `room_id`:
   * **cmd 12** → answered (`G()`→`w()`): cancel the 45 s timer, show remote video (remote uid = `to_uid` = `"2"+W`), start call-duration counter. Nothing is sent in reply.
   * **cmd 15** → terminated with `reason` (1502 declined, 1505 busy, 1507/1509 too hot, 1508 watch-side timeout…); tear down, nothing sent.
   * Messages are dropped if room_id differs, or if `cmd <= last received cmd` (dedupe/out-of-order filter, `zg/x.java:167-171`), or if same `msg_id` as the previous one (`zg/a0.java:143`).
5. 45 s without cmd 12 → send **cmd 15 reason 1508**, close.
6. During the call: **no signalling keepalive at all**. Liveness comes from the media layer: `onUserOffline(uid, reason)` → local end (1504 if reason==1 "dropped", else 1501) **without sending anything**; `onConnectionLost` → 1510 local end; engine error 3601 → send cmd 15 reason 1506.
7. Hangup by us: send **cmd 15** with reason 1503 (before answer) or 1501 (after), then destroy engine (`zg/x.java:262-281`). cmd 15 fields: same room_id / talk_type / from / to as the invite, new msg_id.

The app never retries cmd 11. (The watch does retry its invites with the same room_id — see §5.)
Monitor (talk_type 3): identical signalling; presumably the watch auto-answers silently 🟡.

Minimal client without push: send cmd 11, join channel, treat "remote uid `2W` joined / first remote frame" as answer and "remote offline" as hangup, apply own 45 s timeout, send cmd 15 on exit. Explicit reject/busy (cmd 15 from watch) would be invisible → just looks like a timeout.

## 5. INCOMING call (watch → parent)
### Transport ✅/❓
* **FCM only.** `com/qihoo/kids/watch/lib/core/push/MyFirebaseMessagingService.java`: data field **`encrypt_content`**; if it does not contain the text `business_type` it is base64 → **RC4, key = ASCII of md5hex(session token)** (`h5/g.java:381-413`, RC4 in `com/bumptech/glide/g.java:488-527`) → JSON string → dispatcher `vi/i.java:159-300` `f(json)`.
* "PushManager" `cg/b.java` is only an FCM wrapper (get token → `parents/setPushId`). There is **no app-level socket/MQTT/long connection**; the `com.qihoo.livecloud` code is media only.
* Polling: `parents/getmsg` (every ≥60 s, `HomeActivity.java:179-207`, msg_type from `r5/h.java:448` = `27,28,29,37,38,39`) feeds each `msg_list[]` item into the **same dispatcher** (`HomeActivity.java:431-440`), which does handle business_type 10001. So IF the server stored 10001 messages for `getmsg`, the app code could consume them — but the app never asks for them. ❓ **Live test worth doing**: `parents/getmsg` with `msg_type=10001` (or `27,28,29,37,38,39,10001`, or without msg_type) right after the watch calls. `offline=1` + `expire_time=4320` on send suggest the server queues messages for offline targets, but that may only mean "queue for FCM / the watch's own connection". No other fetch endpoint for pending messages exists in the 169 endpoints.

### Pushed JSON shape 🟡 (`PushCallMsgBean` + `PushBaseBean`)
```json
{"business_type":10001,"msg_id":<long>,"push_time":<ms, server clock>,
 "sender_id":"<D?>","device_id":"<optional>","content":"<base64 of VideoCallMsgBean JSON>",
 "msg_type":..,"cmd_type":..,"private_msg":..,"notify_title":"..","notify_content":".."}
```
Only `business_type`, `push_time`, `content` are actually needed. (business_type 2000 = old 360cloud JSON, 2001 = old juphoon `notice_mess` — other vendors.)

### Handling ✅ (`w8/d.java:188-275`)
1. Drop if `push_time <= last handled video_call_msg_time` (pref).
2. `delay = now + server_time_offset − push_time`.
3. Decode content → bean; `remoteUserId := from_id`; local type: cmd 11 → 1 (invite), cmd 15 → 2 (hangup), else 3.
4. Invite: drop if `room_id` equals the last invite's room_id ("watch retry" filter → the watch re-sends cmd 11 with the same room_id); if delay > 60 s → only write a "missed/timeout" log; else → `a0.C(bean)`.
   Non-invite: drop if delay > 60 s, else → `a0.C(bean)`.
5. `a0.C` (`zg/a0.java:139-342`): if already in a call with another room → reply **cmd 15 reason 1505** (to_uid = incoming from_uid, target_id = incoming from_id, same room_id/talk_type/vendor_id). Otherwise create manager `k(1)` (vendor 8), bean.callType = 2.
6. Callee flow (`zg/x.java` H/k/e/i): start 45 s timer → load engine (roomId = incoming room_id, uid = incoming `to_uid` = `"1"+V`) → show ringing UI.
   * **Accept**: send **cmd 12** (reason 0; to_uid = caller's from_uid, target_id = caller's from_id, same room_id/talk_type/vendor_id) and then `joinChannel()`. On join success: timer cleared, remote video = uid `from_uid`.
   * **Decline**: send **cmd 15 reason 1502**.
   * 45 s without accepting: send **cmd 15 reason 1508**.
   * Caller cancels: we receive cmd 15 (reason 1503) → close.
   * Hangup later: cmd 15 reason 1501.

## 6. How watch responses reach the parent during an outgoing call
Push only (FCM, §5). No polling fallback, no socket. Related pushes: business_type **103** "device too hot" (`PushVideoCallDeviceTooHotBean`: `title`,`content`; toast + cancel monitor, `i7/f.java:204-211`) and **101** "watch did not respond" (`title`,`content`,`cmd_type`).
Without an FCM registration our client cannot get cmd 12/15 → rely on the media channel (§4 "minimal client"). Getting FCM would require emulating an Android FCM client for this app's Firebase project and registering the token with `parents/setPushId` (note: probably replaces the phone's token for this account/session ❓).

## 7. Encryption / values handed to the media layer ✅ (`zg/n.java` case 2, `zg/r.java`, `zg/l.java`, `zg/s.java`)
Signalling itself carries **no key/token**; JSON is only base64'd inside the normal encrypted HTTP envelope.
`VideoCallEncryptHandler.encrypt(String,String,String,String)` is a native **signature** function (`libqhvc_sign.so`, present at `re/native/lib/arm64-v8a/libqhvc_sign.so`), used only to authenticate to 360 livecloud:
```
channelId (cid) = "kid_video_TOMICO"
appKey          = "d35e3a1c0c89b4741985a4d3fb0b1940"
secret          = "2af2b134ff20e8a8141c9f574e3a4cdc"
sign            = encrypt(channelId, roomId, myUid, secret)
kit.setPublicServiceInfo("kid_video_TOMICO", appKey, sign, "kid_video_TOMICO", null)
kit.loadEngine(roomId, myUid, sessionId = md5(nowMs + String(randInt)),
               options{ "use_vendor":"agora", "manage_room":"0" }, handler)
   region ("region"/EU build only): + server_domain = heartbeat_server_domain = "https://iotbear-eu.live.360.cn", set_agora_area="4"
kit.joinChannel()        // no args: room/uid/token come from loadEngine
```
* roomId = signalling `room_id`; myUid = `"1"+V`; remote uid = `"2"+W`.
* Vendor 8 engine config: video 240x240 @10 fps, 200 kbps (overridden by state `s_video_resolution` "w,h" if ability `a_video_set_resolution`==1), software encoder, `setAudioProfile(6)`, channelProfile 1, clientRole 1; `setParameters({message_type 101, device "phone", width, height})`; video enabled for talk_type 1/3, disabled for 0.

## 8. Open questions
1. ✔ `parents/getmsg` returns business_type 10001 when asked with `msg_type=10001` (and `msg_id=0`): incoming calls and the watch's replies work without FCM.
2. ✔ Seen in `getmsg`: the watch's `from_id` = its device id, `room_id` = `<device_id>_<seconds>`, numbers as strings. The FCM envelope itself was never observed.
3. ❓ Server semantics of `offline` / `expire_time` (minutes?).
4. 🟡 `a_video_call` must be 1 for talk_type 1 (not in the abilities quoted); `a_voice_call`=0 → voice (talk_type 0) is refused by the app for this watch; whether the watch would accept it anyway is untested.
5. 🟡 Whether the watch needs cmd 11 before we appear in the channel, and whether it auto-answers monitor calls.
6. Media-layer: what `libqhvc_sign.so` computes and what the livecloud SDK fetches (Agora app id / token) — other agent.
