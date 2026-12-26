# Media layer of a call with a `360cloud_agora_zx307` watch (vendorId 8)

Source: static analysis of Safety Watch 3.3.4 (jadx sources, the dex bytecode, and the arm64 native libs). Nothing here was run against a server when it was written; since then `roomPubrtc` and complete calls on Android were checked live (see `NOTES.md`, "Calls" and "Call codecs").

Paths are relative to `re/src/sources`. Confidence marks: ✅ read directly from code or bytecode, 🟡 inferred, ❓ unknown from static analysis.

## 0. Summary

| Item | Value |
|---|---|
| Agora App ID | Not in the APK. Returned by `GET https://iotbear.live.360.cn:443/stream/roomPubrtc` in `data.pubrtc.appId` ✅ |
| Token | Same response, `data.pubrtc.token`. Passed unchanged to `joinChannel`; an absent field becomes `""` ✅ |
| Channel name | The signalling `room_id`, unchanged ✅ |
| Own uid | Integer: `Integer.parseInt("1" + video_call_id)` (the user's `video_call_id` from login) ✅ |
| Watch uid | Integer: `Integer.parseInt("2" + device.video_call_id)` ✅ |
| Channel profile, role | `CHANNEL_PROFILE_LIVE_BROADCASTING` (1), `CLIENT_ROLE_BROADCASTER` (1) ✅ |
| Encryption | None. `setEncryptionSecret` and `setEncryptionMode` are no-ops in the Agora wrapper ✅ |
| Video source | SDK camera capture. No external source, no dual stream, no data stream ✅ |
| Agora SDK | 4.6.3, full SDK (`io.agora.rtc2`) ✅ |
| Mandatory HTTP call | `GET /stream/roomPubrtc` only (it supplies the App ID and token) ✅ |

## 1. Identifiers passed into the media layer

### 1.1 User ids
`wg/b.java:21-29`:
```java
a(id, z6 /*juphoon*/, z10 /*isParent*/):
  z6  ? (z10 ? "360kid0"+id : "360kid1"+id)
      : (z10 ? "1"+id       : "2"+id)
```
* Own id: `qg/a.java:38-45` gives `wg.b.a(loginUserInfo.getVideoCallId(), false, true)`, so `"1" + video_call_id`. In the same object `h()` is the qid (used for `from_id`) and field `f12169f` is this "1…" id (used for `from_uid`).
* Watch id: `f5/a.java:230` gives `wg.b.a(deviceBean.getVideoCallId(), false, false)`, so `"2" + device video_call_id`. The device field is `video_call_id` (`DeviceBean.KEY_VIDEO_CALL_ID`).
* The Agora wrapper does `Integer.parseInt(uidString)` (`QHLiveCloudUseAgora.java:1063`). If the string is not a valid int32, `joinChannel` returns -101. No string user accounts are used.

### 1.2 Room id and channel
`wg/b.java:60-64`, outgoing call, vendor ≠ 12:
```
room_id = from_uid + "_" + msg_id        // e.g. "1<video_call_id>_<epoch millis>"
```
For an incoming call the room id comes from the watch's message. `zg/x.java:109-119` sets:
* `mRoomId = msg.room_id`
* caller: `myUid = msg.from_uid`, `remoteUid = msg.to_uid`
* callee: `myUid = msg.to_uid`, `remoteUid = msg.from_uid`

The Agora channel name is the room id with no transformation: `QHVCInteractiveKit.java:303` calls `joinChannel(roomId, userId, 1)`, which reaches `mRtcEngine.joinChannel(token, roomId, "", uidInt)` at `QHLiveCloudUseAgora.java:1075,1768`.

### 1.3 Vendor selection
`f5/a.java:201-250`. `a_video_call_type == "360cloud_agora_zx307"` maps to 8, but **only when ability `a_video_call_cmd == 1`**.

If `a_video_call_cmd == 0`, the app remaps 8 to vendorId **16** (`zg/h.java`). That path uses `use_vendor = "juphoon"` and the old 7/8/11/12/13 signalling, not Agora. Check `a_video_call_cmd` in the watch's cloud config. Any other value shows "app too old".

Manager classes (`zg/a0.java:200-228`): 5 → `zg.l`, 7 → `zg.k(2)`, 8 → `zg.k(1)`, 9 → `zg.k(0)`. All four put `use_vendor = "agora"` (`zg/l.java:14`).

## 2. HTTP calls made by the livecloud interact SDK

### 2.1 Static credentials ✅
`zg/n.java:41-43`, set at app start from `oa/b.java:317-320`:
```
channelId  (cid)    = "kid_video_TOMICO"
appKey     (ak)     = "d35e3a1c0c89b4741985a4d3fb0b1940"
secret     (sk)     = "2af2b134ff20e8a8141c9f574e3a4cdc"
businessId / appId  = "kid_video_TOMICO"   (QHVCSdkConfig.setAppId; getBusinessId() returns appId)
serviceName (app_name) = "kid_video_TOMICO"
```
`zg/r.java:50` calls `kit.setPublicServiceInfo("kid_video_TOMICO", appKey, usign, "kid_video_TOMICO", null)`.

### 2.2 `usign` (per room, per user) ✅
`VideoCallEncryptHandler.encrypt(channelId, roomId, userId, secret)` is native, in `libqhvc_sign.so` (`Java_…_VideoCallEncryptHandler_encrypt` at 0x1b10, disassembled):
```
usign = lowercase_hex( MD5( "app_name__" + channelId + "room_id__" + roomId + "uid__" + userId + secret ) )
```
`userId` is the string form ("1…").

### 2.3 Base URLs ✅
`ServerApi.java:37-43`:
* Default room server and heartbeat server: `https://iotbear.live.360.cn:443`
* EU accounts only (the app's "region" flag, the same flag that selects `m.kidswatch-eu.com`), `zg/r.java:53-57`: `server_domain` and `heartbeat_server_domain` become `https://iotbear-eu.live.360.cn`, and `set_agora_area = "4"` (`RtcEngineConfig.mAreaCode = AREA_CODE_EU`).
* A global (`api.kidswatch-sg.com`) account uses the default, with no area code set.
* `manage_room` is always `"0"` (`zg/r.java:52`), so the `/room/getMemberIDList` polling is off.

### 2.4 Common parameters and signature ✅
Added to every request (`ServerApi.java:672-687`):
```
app_name = "kid_video_TOMICO"
sid      = sessionId = MD5hex(currentTimeMillis + String(random int))   // zg/r.java:59, any 32-hex string
ts       = unix seconds + serverTimeAdjust    // adjust = pubrtc.timestamp - local seconds, 0 for the first call
ostype   = "android"
ver      = "3.8.1.26060201"                   // QHVCInteractiveKit.VERSION
platform = "video"
```
One header, `Authorization` (`ServerApi.java:635-670`):
```
Authorization: <appKey> + ":" + SHA1hex( path + "\n" + sign + "\n" + usign )
```
* **The `\n` is the two characters backslash and `n`, not a newline.** The dex holds exactly one 2-byte string `\n`, used here.
* `path` is for example `/stream/roomPubrtc`.
* `sign = Stats.getSign(q)`, where `q` is `k=v&k=v…` over all non-empty parameters with **raw, un-encoded** values.
* `Stats.getSign` is native, in `libtranscore.so` (`Java_…_Stats_getSign` at 0x1ffa6c, disassembled): split on `&` then `=`, sort the keys bytewise ascending, concatenate `key + "__" + value` for each key with **no separator between pairs and no secret**, then lowercase MD5 hex.
* SHA1 output is lowercase hex.

Reference implementation and test vector (computed locally):
```python
import hashlib
ak="d35e3a1c0c89b4741985a4d3fb0b1940"; sk="2af2b134ff20e8a8141c9f574e3a4cdc"; ch="kid_video_TOMICO"
def usign(room, uid): return hashlib.md5(f"app_name__{ch}room_id__{room}uid__{uid}{sk}".encode()).hexdigest()
def authorization(path, params, room, uid):
    s = "".join(k+"__"+params[k] for k in sorted(params) if params[k])
    sign = hashlib.md5(s.encode()).hexdigest()
    return ak + ":" + hashlib.sha1((path + "\\n" + sign + "\\n" + usign(room, uid)).encode()).hexdigest()

# room="112345678_1766430000000", uid="112345678", sid="0123456789abcdef0123456789abcdef", ts="1766430000", vendor="agora"
# usign  = e605ac2daa413ed2401680c85bc1dca8
# sign   = cdd5ab13ece720cc3791fbf245d23f70
#   (MD5 of "app_name__kid_video_TOMICOostype__androidplatform__videoroom_id__112345678_1766430000000sid__0123…cdefts__1766430000uid__112345678vendor__agoraver__3.8.1.26060201")
# Authorization = d35e3a1c0c89b4741985a4d3fb0b1940:6b853350c6772da17af617b5ee22f6928ca77bf8
```
Transport (`network/LiveCloudHttp.java`): `HttpURLConnection`, 15 s timeouts, up to 3 retries.
* GET: parameters go in the query string, values URL-encoded (`URLEncoder`, UTF-8).
* POST: body is `k=urlenc(v)&…`. No Content-Type is set explicitly, so `HttpURLConnection` defaults to `application/x-www-form-urlencoded`.

Responses are JSON `{errno, errmsg, data}`. `errno != 0` is a failure.

### 2.5 The calls

| # | Call | When | Extra parameters | Needed for the Agora join? |
|---|---|---|---|---|
| 1 | `GET /stream/roomPubrtc` | `loadEngine()` (`QHVCInteractiveKit.java:467`, `ServerApi.java:813`) | `room_id`, `uid` (string "1…"), `vendor = "agora"` | **Yes.** Supplies App ID and token |
| 2 | `POST /room/join` | In Agora `onJoinChannelSuccess`, role broadcaster (`QHLiveCloudUseAgora.java:461`, `QHLieCloudUseBase.java:207`, `ServerApi.java:769`) | `room_id`, `uid`, `bind = "0"`, `vendor = "agora"`. `room_push`, `room_opt`, `push_addr`, `pull_addr`, `option` are all empty here and omitted | Not for Agora. Server-side room bookkeeping 🟡 |
| 3 | `POST /room/userHeartbeat` (heartbeat domain) | From Agora `onRtcStats` (every 2 s), sent when `heartbeat_duration*1000 - 3000` ms have passed. Default 15 s gives about every 12 s (`QHLiveCloudUseAgora.java:598-601`) | `room_id`, `uid` | Not for Agora 🟡 |
| 4 | `POST /room/quit` | Only inside `kit.leaveChannel()`, which **the app never calls**. Hang-up goes `stopPreview()` then `kit.destroy()` then `RtcEngine.destroy()` (`zg/x.java:226,299`, `zg/n.java`) | `room_id`, `uid` | No. The official app never sends it |
| – | `/room/getMemberIDList`, `/room/updateRoomOption`, `/room/updateMemberOption`, `/room/getList`, `/stream/getPushCtx`, `/stream/getPullCtx` | Not reached in this flow (`manage_room = 0`, no mix stream) | | No |

Response fields used from call 1 (`ServerApi.java:837-858`, `QHVCInteractiveKit.java:476-508`):
```
data.pubrtc.vendor      must be contained in "agora" (case-insensitive), else onError(3603, 4)
data.pubrtc.appId       → RtcEngineConfig.mAppId
data.pubrtc.token       → joinChannel token
data.pubrtc.aesKey      stored, never used for Agora
data.pubrtc.appKey      parsed, unused
data.pubrtc.timestamp   → serverTimeAdjust for later "ts"
data.pubrtc.qosAppName  telemetry only
data.room.heartbeat_duration  (seconds, string) → heartbeat period
data.room.heartbeat_domain, ctime, mtime       parsed, unused
```
If `/room/join` fails, the SDK raises `onError(3601, errno)` and the app hangs up with reason 1506 (`zg/m.java:33-38`). Whether the server or the watch depends on `/room/join` and the heartbeat (for example a server that closes rooms with no heartbeat) is ❓. Mimic calls 2 and 3 to stay safe.

### 2.6 Telemetry (not needed)
* `Stats.*` native calls in `libtranscore.so` (session start/stop, `notifyStat`, `QHLCQOSStats`, `QHLCInteractFeedback.notifyRtcStreamStatus`). Hosts seen in the lib: `qos.live.360.cn/vc.gif`, `fb.live.360.cn/{fb,meg,mic}.gif`, `speed.live.360.cn`, `sdk.live.360.cn` (cloud control).
* `QHVCAppAuth` (`https://auth.vcloud.360.cn/ApiAuth/getAppidInfo`) is off unless cloud control enables it. Its status defaults to 1 (OK), so `loadEngine` proceeds. It is only a client-side gate.
* Firebase analytics events `on_videocall*`.

## 3. Agora configuration

### 3.1 Engine creation ✅
`QHLiveCloudUseAgora.java:1741-1765`:
```java
RtcEngineConfig c = new RtcEngineConfig();
c.mContext = ctx; c.mAppId = pubrtc.appId; c.mEventHandler = handler;
if (agoraArea != -1) c.mAreaCode = agoraArea;      // only EU accounts (4)
engine = RtcEngine.create(c);
// setLogFile(...) only if a log dir is configured
```

### 3.2 `configEngine` ✅
`zg/s.java`, checked against the bytecode. It runs right after `onLoadEngineSuccess`, before `joinChannel`, in this order:

1. `setParameters('{"message_type_key":101,"device_type_key":"phone","device_width_key":W,"device_height_key":H}')`. The wrapper reads `device_type_key` and then forwards the same string to `RtcEngine.setParameters`, where it is presumably rejected 🟡. Because the type is `"phone"` and not `"watch"`, the wrapper's `{"che.audio.specify.codec":"G722"}` at `startPreview` is **not** applied (`QHLiveCloudUseAgora.java:746-750`).
2. `useHardwareEncoder(true)` → `setParameters('{"che.hardware_encoding":1}')`, unless the cloud setting `enableHwEncodeH264 == 1` (default is 2) (`QHLiveCloudUseAgora.java:1728-1739`).
3. `setParameters('{"rtc.video.enable_sr":{"enabled":false,"mode":2}}')` (super-resolution off).
4. Vendor-specific step:
   * **8**: `useHardwareEncoder(false)`, then `setAudioProfile(6)`. The `false` call does nothing in the wrapper (it returns -1 without setting a parameter), so `che.hardware_encoding:1` from step 2 stays on. The intent was clearly a software encoder; set `{"che.hardware_encoding":0}` if you want that.
   * **7**: `setParameters('{"engine.video.codec_type":"20"}')`, `setAudioProfile(6)`.
   * **9**: `setParameters('{"che.video.videoCodecIndex": 19}')`, `setAudioProfile(6)`.
   * **5**: nothing (default audio profile).
5. `talkType == 1 || talkType == 3` → `enableVideo()`, otherwise `disableVideo()`.
6. `setChannelProfile(1)`, `setClientRole(1)`.
7. If not (caller and talkType 3): `setVideoProfileEx(W, H, fps, kbps)`. Otherwise (monitor, caller): `enableLocalVideo(false)` and `muteLocalVideoStream(true)`.

`setAudioProfile(6)` is the single-argument v4 call. 6 has no named constant in this build's `Constants.java`; it is `AUDIO_PROFILE_IOT` in Agora 4.x 🟡. No audio scenario is set. No codec parameter is set for vendor 8, so the video codec is the SDK default (H.264 🟡).

Defaults per vendor (bytecode `zg/s.run` 0x0c-0x7c):

| vendorId | W×H | fps | bitrate (kbps) |
|---|---|---|---|
| 5 (agora) | 160×180 | 10 | 120 |
| 7 (zx8910) | 176×176 | 5 | 200 |
| **8 (zx307)** | **240×240** | **10** | **200** |
| 9 (zx117) | 240×284 | 10 | 400 |
| 12 (juphoon) | 240×320 | 10 | 120 |

**Override** (`wg/b.java:31-41`, `zg/s.java:71-79`): if the watch has ability `a_video_set_resolution == 1`, W and H are parsed from state `s_video_resolution` (`"W,H"`). For this watch that gives **240×320**; fps and bitrate stay 10 and 200.

`setVideoProfileEx` (`QHLiveCloudUseAgora.java:1537-1557`):
```java
VideoEncoderConfiguration cfg = new VideoEncoderConfiguration(W, H, FRAME_RATE_FPS_15, kbps, ORIENTATION_MODE_FIXED_PORTRAIT);
cfg.frameRate = clamp(fps, 1, 60);     // 10
cfg.minBitrate = kbps / 2;             // 100
engine.setVideoEncoderConfiguration(cfg);
```

### 3.3 At join ✅
`QHLiveCloudUseAgora.java:1057-1086`:
```java
engine.setParameters("{\"che.video.maxVideoPayload\":1200}");
// {"che.audio.specify.codec":"G722"} only if channelNo > 0 — never set by this app
engine.joinChannel(token, roomId, "", Integer.parseInt(myUid));     // legacy 4-arg join, no ChannelMediaOptions
```

### 3.4 Not used ✅
* Encryption: the wrapper's `setEncryptionMode` and `setEncryptionSecret` return 0 without touching the engine, and `enableEncryption` appears nowhere in the app or SDK glue. `VideoCallEncryptHandler` is only the `usign` MD5 from §2.2; it has nothing to do with media encryption.
* Dual stream: `enableDualStreamMode` and `setLowStreamVideoProfile` are only reachable through `setCloudControlRole`, which the app does not call.
* Data streams: `createDataStream` and `sendStreamMessage` wrappers exist but are never called.
* External video source: `QHLiveCloudVideoSourceForAgora` is created only when `mUserVideoCapture` is true (`openCollectingData()`), which only the unused automation proxy calls. The SDK camera is used.
* Audio/video frame observers: only on `setAudioFrameCallback`, not called.
* RTMP push and transcoding: push address and mix config are empty.

### 3.5 Rendering ✅
* Local: `setupLocalVideo(new VideoCanvas(SurfaceView, 1 /*HIDDEN*/, myUidInt))` then `startPreview()`. Only when talkType == 1 (`zg/t.java`).
* Remote: `setupRemoteVideo(new VideoCanvas(SurfaceView, 2 /*FIT*/, watchUidInt))` (`zg/u.java`), when talkType ≠ 0.

## 4. Talk types

`talk_type`: **0 = voice, 1 = video, 3 = monitor**. 2 appears only in the old 7/22 signalling path and is not a media mode here.

| | Video (1) | Voice (0) | Monitor (3), parent is caller |
|---|---|---|---|
| `enableVideo` / `disableVideo` | `enableVideo()` | `disableVideo()` | `enableVideo()` |
| Encoder config | W×H@10, 200 kbps | Set but irrelevant | Not set |
| Local video | Camera published, preview shown | None | `enableLocalVideo(false)` + `muteLocalVideoStream(true)` (twice: `zg/s.java:149-150`, `zg/x.java:246-250`) |
| Local audio | Published | Published | `muteLocalAudioStream(true)` (`zg/x.java:243-245`) |
| Remote subscribe | Audio + video (auto) | Audio | Audio + video (auto). Nothing is muted on the receive side, so the parent hears and sees the watch |
| Local preview | Yes | No | No |
| Remote view | Yes | No (avatar UI) | Yes |
| UI | All buttons | No camera buttons | No camera or mic buttons |

Role stays BROADCASTER in all three. Monitor is a broadcaster that publishes nothing.

In-call controls (`bh/c.java`):
* Mic: `muteLocalAudioStream(b)`. For device types {145, 149, 914, 916} (`me/a.java`) it uses `adjustRecordingSignalVolume(b ? 0 : 100)` instead. The watch here is type 920, so it gets the normal mute.
* Camera off: `muteLocalVideoStream(b)`.
* Switch camera: `switchCamera()`.
* Speaker: `setEnableSpeakerphone(b)`.
* Volume keys: `adjustPlaybackSignalVolume(streamVol * 100 / max * 2)`.
* "Switch watch camera" is a signalling message (cmd 101), not media.

## 5. Agora SDK shipped ✅

* `strings libagora-rtc-sdk.so` gives `4.6.3` (next to `"Agora SDK ver %s build %d"`). The Java API is `io.agora.rtc2.*`.
* Native libs in `config.arm64_v8a.apk` `lib/arm64-v8a`:
  * Core: `libagora-rtc-sdk.so`, `libagora-fdkaac.so`, `libagora-ffmpeg.so`, `libagora-soundtouch.so`, `libaosl.so`
  * Extensions: `libagora_ai_echo_cancellation_extension.so`, `libagora_ai_noise_suppression_extension.so`, `libagora_audio_beauty_extension.so`, `libagora_clear_vision_extension.so`, `libagora_content_inspect_extension.so`, `libagora_face_capture_extension.so`, `libagora_face_detection_extension.so`, `libagora_lip_sync_extension.so`, `libagora_screen_capture_extension.so`, `libagora_segmentation_extension.so`, `libagora_spatial_audio_extension.so`, `libagora_video_av1_encoder_extension.so`, `libagora_video_encoder_extension.so`, `libagora_video_quality_analyzer_extension.so`, `libvideo_dec.so`, `libvideo_enc.so`
  * Non-Agora: `libZegoAVKit.so`, `libmtc.so` (Juphoon), `libtranscore.so` (Qihoo stats/sign), `libqhvc_sign.so`
* That set is the full SDK: **`io.agora.rtc:full-sdk:4.6.3`** 🟡. I did not check that this exact version exists on Maven Central; if not, take the nearest 4.6.x. Any 4.x should interoperate. A lite or voice-only artifact also works if you drop the extensions, since none is enabled by the app.
* API used: `RtcEngine.create(RtcEngineConfig)`, `setParameters`, `setAudioProfile(int)`, `enableVideo`/`disableVideo`, `setChannelProfile`, `setClientRole(int)`, `setVideoEncoderConfiguration`, `setupLocalVideo`/`setupRemoteVideo`, `startPreview`, `joinChannel(token, channel, optionalInfo, uid)`, `muteLocal*`, `enableLocalVideo`, `setEnableSpeakerphone`, `switchCamera`, `RtcEngine.destroy()`.

## 6. Lifecycle

### 6.1 Parent calls watch ✅
1. UI builds the call message (cmd 11, vendor 8, `room_id = from_uid_msgid`, talk_type, call_type 1) and opens `VideoCallActivity` (`zg/x.java:122-124`). A 45 s timer starts; on expiry the app hangs up with reason 1508.
2. After permissions (CAMERA, RECORD_AUDIO, and BLUETOOTH_CONNECT on API 31+): `loadEngine` (`zg/r.java`): `setPublicServiceInfo(...)`, then `GET /stream/roomPubrtc`, then `RtcEngine.create(appId)`, then `onLoadEngineSuccess(roomId, uid)`.
3. `onLoadEngineSuccess` (`zg/x.java:233-259`): `configEngine` (§3.2), then **send the call signalling message (cmd 11)**, then the monitor mutes if talkType 3, then **`joinChannel()` immediately**. The parent is in the channel before the watch answers.
4. Activity: create SurfaceViews, `setupLocalVideo` + `startPreview` (video only), play ring-back.
5. Agora `onJoinChannelSuccess`: `POST /room/join`, then `setEnableSpeakerphone(true)` (`zg/x.java:216`). Caller UI does not change yet.
6. Signalling cmd 12 from the watch means answered (`zg/x.java:174-176`, then `w()`): `setupRemoteVideo(view, FIT, watchUid)`, show the in-call UI, stop the ring-back, cancel the 45 s timer, start the 1 s duration counter.
7. Hang up (`d(reason)`): send cmd 15 with the reason, `stopPreview()`, then on activity destroy `kit.destroy()` → `RtcEngine.destroy()`. No `leaveChannel`, no `/room/quit`.

### 6.2 Watch calls parent ✅
1. cmd 11 arrives → `loadEngine` immediately (`zg/x.java:126-127`) → `onLoadEngineSuccess` → `configEngine` → open the activity and ring. **No join yet.**
2. User taps answer → `e()`: send cmd 12, then `joinChannel()`.
3. `onJoinChannelSuccess` → speaker on, `setupRemoteVideo`, in-call UI, timer (`zg/x.java:206-229`).

### 6.3 Engine callbacks the app acts on ✅
`zg/m.java`, through `QHLiveCloudUseAgora.initHandler`:

| Agora callback | App reaction |
|---|---|
| `onJoinChannelSuccess` | `/room/join`, speaker on. Callee: also attach the remote view and start the timer |
| `onUserOffline(uid, reason)` | **Call ends.** reason 1 (DROPPED) → end reason 1504, otherwise 1501. Ignored if the activity is gone |
| `onConnectionLost` | End reason 1510. The wrapper also re-fires it at 5 s and then every 20 s until rejoin, up to 8 times |
| `onError(17/101/102/109/110)` | Mapped to type 3601 (JOIN_ERR): send hang-up 1506 and end. Other errors (type 3602) are only logged |
| `onRtcStats` | Drives the `/room/userHeartbeat` cadence |
| `onFirstRemoteVideoFrame`, `onFirstRemoteVideoDecoded`, `onUserJoined`, `onUserMuteVideo`, `onLeaveChannel` | Logged only |

"Connected" for the caller is decided by **signalling cmd 12**, not by a media callback. For the callee it is the local `onJoinChannelSuccess`. "Peer left" is signalling cmd 15 or Agora `onUserOffline`.

Three overrides in the wrapper (`onFirstLocalVideoFrame`, `onLocalVideoStats`, `onWarning`) have v3 signatures without `@Override`; they never fire on SDK 4.x.

## 7. Minimal Kotlin recipe (vendor 8)

```kotlin
// 0. inputs: myVcId (login video_call_id), devVcId (device video_call_id), talkType, roomId
val myUid = "1$myVcId"; val peerUid = "2$devVcId"
// outgoing: roomId = "${myUid}_${System.currentTimeMillis()}" (same value as msg_id in the call message)

// 1. GET https://iotbear.live.360.cn:443/stream/roomPubrtc?room_id=..&uid=$myUid&vendor=agora&app_name=kid_video_TOMICO
//      &sid=<32hex>&ts=<sec>&ostype=android&ver=3.8.1.26060201&platform=video
//    Header Authorization: ak:SHA1(path + "\\n" + sign + "\\n" + usign)      (§2.4)
//    → data.pubrtc.appId, data.pubrtc.token, data.pubrtc.timestamp, data.room.heartbeat_duration

val cfg = RtcEngineConfig().apply { mContext = ctx; mAppId = appId; mEventHandler = handler }
val e = RtcEngine.create(cfg)
e.setParameters("""{"che.hardware_encoding":1}""")
e.setParameters("""{"rtc.video.enable_sr":{"enabled":false,"mode":2}}""")
e.setAudioProfile(6)
if (talkType == 1 || talkType == 3) e.enableVideo() else e.disableVideo()
e.setChannelProfile(Constants.CHANNEL_PROFILE_LIVE_BROADCASTING)
e.setClientRole(Constants.CLIENT_ROLE_BROADCASTER)
if (talkType == 3) { e.enableLocalVideo(false); e.muteLocalVideoStream(true); e.muteLocalAudioStream(true) }
else e.setVideoEncoderConfiguration(VideoEncoderConfiguration(240, 320, FRAME_RATE.FRAME_RATE_FPS_15, 200,
        ORIENTATION_MODE.ORIENTATION_MODE_FIXED_PORTRAIT).apply { frameRate = 10; minBitrate = 100 })
if (talkType == 1) { e.setupLocalVideo(VideoCanvas(localSv, RENDER_MODE_HIDDEN, myUid.toInt())); e.startPreview() }
e.setParameters("""{"che.video.maxVideoPayload":1200}""")
e.joinChannel(token, roomId, "", myUid.toInt())
// onJoinChannelSuccess: POST /room/join (room_id, uid, bind=0, vendor=agora + common); e.setEnableSpeakerphone(true)
// every ~12 s: POST /room/userHeartbeat (room_id, uid + common)
// on answer (signalling cmd 12): e.setupRemoteVideo(VideoCanvas(remoteSv, RENDER_MODE_FIT, peerUid.toInt()))
// onUserOffline(peer) / onConnectionLost → end call; hang up: RtcEngine.destroy()
```
Use 240×320 only when the watch reports `a_video_set_resolution == 1` and `s_video_resolution == "240,320"`; otherwise 240×240.

## 8. Open questions

1. **App ID and token values** are only known at runtime from `roomPubrtc`. Whether the token is empty (project without certificate) or a real token bound to (channel, uid) is unknown. If bound, the uid must be exactly `"1" + video_call_id`.
2. The **`getSign` and `Authorization` algorithm** comes from disassembly and is unverified against the server. The literal backslash-n separator is the most likely place for a surprise; if the server returns an auth error, re-check that first.
3. Whether `/room/join` and `/room/userHeartbeat` are enforced server-side (room expiry), or the watch relies on them.
4. **`a_video_call_cmd`** of the watch: it must be 1 for the vendor-8 Agora path. If it is 0, the app uses vendorId 16 with Juphoon and this spec does not apply.
5. Audio codec negotiated with the watch. The app sets profile 6 and no explicit codec; G722 is only forced for `device_type_key == "watch"`. Should be transparent with the same SDK and profile. Seen live on 2026-12-25 (the Portal's Agora log): the watch sends G.722 audio and H.264 video 240×240; see `NOTES.md`, "Call codecs".
6. Watch-side behaviour (what it publishes, its own profile, what it does in monitor mode) is not visible in the parent app.
7. Whether `io.agora.rtc:full-sdk:4.6.3` is published on Maven Central.
8. Does `video_call_id` always fit `"1" + id` in a signed int32? The app assumes so; otherwise join fails with -101.

