// Windows only (feature "native-calls"): the media side of a call, done with Agora's native Windows
// library and set up like Calls.kt. The pictures are drawn by the library
// into two child windows of the app's window, which the page keeps over its #call-remote and #call-local.
// A few C functions around IRtcEngine, called from src/nativecall.rs.

#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <atomic>
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <string>

#include <IAgoraRtcEngine.h>
#include <IAudioDeviceManager.h>

using namespace agora;
using namespace agora::rtc;

extern "C" {
typedef void (*kw_event_cb)(const char* type, int code);
typedef void (*kw_log_cb)(const char* line);
}

namespace {

std::mutex g_lock;            // guards g_engine; never held while the library calls back
IRtcEngine* g_engine = nullptr;
kw_event_cb g_event = nullptr;
kw_log_cb g_log = nullptr;
unsigned g_peer = 0;
bool g_video = false;
// Where the pictures are drawn. Made, moved and destroyed on the main thread only.
std::atomic<HWND> g_remote_view{nullptr}, g_local_view{nullptr};
HWND g_remote_set = nullptr, g_local_set = nullptr;  // what the engine was last given (under g_lock)

void logf(const char* fmt, ...) {
  kw_log_cb cb = g_log;
  if (!cb) return;
  char buf[1500];
  va_list ap;
  va_start(ap, fmt);
  vsnprintf(buf, sizeof buf, fmt, ap);
  va_end(ap);
  cb(buf);
}

void emit(const char* type, int code = 0) {
  kw_event_cb cb = g_event;
  if (cb) cb(type, code);
}

const char* who(unsigned uid) { return uid == g_peer ? "watch" : "other"; }

class Handler : public IRtcEngineEventHandler {
 public:
  void onJoinChannelSuccess(const char* channel, uid_t uid, int elapsed) override {
    logf("native: in the channel %s as %u after %d ms", channel ? channel : "", uid, elapsed);
    emit("joined");
  }
  void onUserJoined(uid_t uid, int) override {
    logf("native: joined: %u (%s)", uid, who(uid));
    if (uid == g_peer) emit("peer-joined");
  }
  void onUserOffline(uid_t uid, USER_OFFLINE_REASON_TYPE reason) override {
    logf("native: left: %u (%s) reason %d", uid, who(uid), (int)reason);
    if (uid == g_peer) emit("peer-left", (int)reason);
  }
  void onConnectionLost() override {
    logf("native: connection lost");
    emit("lost");
  }
  void onConnectionStateChanged(CONNECTION_STATE_TYPE state, CONNECTION_CHANGED_REASON_TYPE reason) override {
    logf("native: connection state %d reason %d", (int)state, (int)reason);
  }
  void onError(int err, const char* msg) override {
    logf("native: engine error %d %s", err, msg ? msg : "");
    // The errors after which the phone app gives up (as in Calls.kt).
    if (err == 17 || err == 101 || err == 102 || err == 109 || err == 110) emit("error", err);
  }
  void onLocalVideoStateChanged(VIDEO_SOURCE_TYPE source, LOCAL_VIDEO_STREAM_STATE state, LOCAL_VIDEO_STREAM_REASON reason) override {
    logf("native: our picture: source %d state %d reason %d (state 1 capturing, 2 encoding, 3 failed)", (int)source, (int)state, (int)reason);
  }
  void onFirstLocalVideoFrame(VIDEO_SOURCE_TYPE, int width, int height, int) override {
    logf("native: first picture from the camera %dx%d", width, height);
  }
  void onFirstLocalVideoFramePublished(VIDEO_SOURCE_TYPE, int elapsed) override {
    logf("native: first picture published after %d ms", elapsed);
  }
  void onVideoPublishStateChanged(VIDEO_SOURCE_TYPE, const char*, STREAM_PUBLISH_STATE before, STREAM_PUBLISH_STATE now, int) override {
    logf("native: picture publish state %d -> %d (3 = published)", (int)before, (int)now);
  }
  void onLocalAudioStateChanged(LOCAL_AUDIO_STREAM_STATE state, LOCAL_AUDIO_STREAM_REASON reason) override {
    logf("native: our sound: state %d reason %d", (int)state, (int)reason);
  }
  void onLocalVideoStats(VIDEO_SOURCE_TYPE, const LocalVideoStats& s) override {
    logf("native: sending picture %dx%d %d fps %d kbit/s (camera %dx%d %d fps, codec %d, hardware encoder %d, frames %d)",
         s.encodedFrameWidth, s.encodedFrameHeight, s.sentFrameRate, s.sentBitrate, s.captureFrameWidth,
         s.captureFrameHeight, s.captureFrameRate, (int)s.codecType, s.hwEncoderAccelerating, s.encodedFrameCount);
  }
  void onLocalAudioStats(const LocalAudioStats& s) override {
    logf("native: sending sound %d kbit/s codec %d %d Hz", s.sentBitrate, s.internalCodec, s.sentSampleRate);
  }
  void onRemoteVideoStats(const RemoteVideoStats& s) override {
    logf("native: receiving picture from %s %dx%d %d kbit/s decoded %d fps lost %d%%", who(s.uid), s.width, s.height,
         s.receivedBitrate, s.decoderOutputFrameRate, s.packetLossRate);
  }
  void onRemoteAudioStats(const RemoteAudioStats& s) override {
    logf("native: receiving sound from %s %d kbit/s lost %d%%", who(s.uid), s.receivedBitrate, s.audioLossRate);
  }
  void onUserEnableVideo(uid_t uid, bool on) override { logf("native: %s announces video %d", who(uid), (int)on); }
  void onUserMuteVideo(uid_t uid, bool muted) override { logf("native: %s announces picture muted %d", who(uid), (int)muted); }
  void onRemoteVideoStateChanged(uid_t uid, REMOTE_VIDEO_STATE state, REMOTE_VIDEO_STATE_REASON reason, int) override {
    logf("native: %s picture state %d reason %d", who(uid), (int)state, (int)reason);
  }
};

Handler g_handler;

/** True when the name the page knows (`want`) and the library's name are about the same device. */
bool same(const char* want, const char* name) {
  if (!want || !*want || !name || !*name) return false;
  return strstr(want, name) != nullptr || strstr(name, want) != nullptr;
}

void call(const char* what, int r) {
  if (r != 0) logf("native: %s returned %d", what, r);
}

/** Use the devices chosen in "Camera and sound" (by name), and log what there is. */
void devices(IRtcEngine* e, bool video, const char* cam, const char* mic, const char* spk) {
  char name[MAX_DEVICE_ID_LENGTH], id[MAX_DEVICE_ID_LENGTH];
  if (video) {
    AVideoDeviceManager vdm(e);
    IVideoDeviceCollection* list = vdm.get() ? vdm->enumerateVideoDevices() : nullptr;
    if (list) {
      bool set = false;
      for (int i = 0; i < list->getCount(); i++) {
        if (list->getDevice(i, name, id) != 0) continue;
        // No choice, or the chosen one is gone: the first one.
        bool use = !set && (same(cam, name) || !cam || !*cam);
        logf("native: camera %d: %s%s", i, name, use ? "  <- used" : "");
        if (use) { call("camera setDevice", vdm->setDevice(id)); set = true; }
      }
      if (!set) logf("native: the chosen camera is not there: the library's default one");
      list->release();
    } else {
      logf("native: the cameras could not be listed");
    }
  }
  AAudioDeviceManager adm(e);
  if (!adm.get()) { logf("native: the sound devices could not be listed"); return; }
  for (int kind = 0; kind < 2; kind++) {
    const char* want = kind ? spk : mic;
    const char* label = kind ? "speaker" : "microphone";
    IAudioDeviceCollection* list = kind ? adm->enumeratePlaybackDevices() : adm->enumerateRecordingDevices();
    if (!list) continue;
    bool set = false;
    for (int i = 0; i < list->getCount(); i++) {
      if (list->getDevice(i, name, id) != 0) continue;
      bool use = !set && same(want, name);
      logf("native: %s %d: %s%s", label, i, name, use ? "  <- used" : "");
      if (use) { call("sound setDevice", kind ? adm->setPlaybackDevice(id) : adm->setRecordingDevice(id)); set = true; }
    }
    if (!set) {
      logf("native: using the Windows default %s", label);
      call("follow the Windows default", kind ? adm->followSystemPlaybackDevice(true) : adm->followSystemRecordingDevice(true));
    }
    list->release();
  }
}

/** Give the engine the windows to draw into, when they are there and it does not have them yet. */
void canvases(IRtcEngine* e) {
  HWND remote = g_remote_view.load(), local = g_local_view.load();
  if (remote && remote != g_remote_set) {
    call("setupRemoteVideo", e->setupRemoteVideo(VideoCanvas(remote, media::base::RENDER_MODE_FIT, VIDEO_MIRROR_MODE_DISABLED, g_peer)));
    g_remote_set = remote;
  }
  if (local && local != g_local_set) {
    call("setupLocalVideo", e->setupLocalVideo(VideoCanvas(local, media::base::RENDER_MODE_HIDDEN, VIDEO_MIRROR_MODE_ENABLED, 0)));
    g_local_set = local;
  }
}

/** The page's own window (the web view) must not paint over the picture windows laid on it. */
BOOL CALLBACK clip_sibling(HWND child, LPARAM parent) {
  if (GetParent(child) != (HWND)parent || child == g_remote_view.load() || child == g_local_view.load()) return TRUE;
  LONG_PTR style = GetWindowLongPtrW(child, GWL_STYLE);
  if (!(style & WS_CLIPSIBLINGS)) {
    SetWindowLongPtrW(child, GWL_STYLE, style | WS_CLIPSIBLINGS);
    SetWindowPos(child, nullptr, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
  }
  return TRUE;
}

void place(std::atomic<HWND>& view, HWND parent, int show, int x, int y, int w, int h) {
  HWND v = view.load();
  if (!v) {
    if (!show) return;
    v = CreateWindowExW(WS_EX_NOACTIVATE, L"STATIC", L"", WS_CHILD | WS_CLIPSIBLINGS | WS_DISABLED | SS_BLACKRECT, x, y, w, h,
                        parent, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!v) { logf("native: a picture window could not be made (%lu)", GetLastError()); return; }
    view.store(v);
    EnumChildWindows(parent, clip_sibling, (LPARAM)parent);
  }
  if (show && w > 0 && h > 0) SetWindowPos(v, HWND_TOP, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
  else ShowWindow(v, SW_HIDE);
}

void set_camera(IRtcEngine* e, bool on) {
  call("enableLocalVideo", e->enableLocalVideo(on));
  call("muteLocalVideoStream", e->muteLocalVideoStream(!on));
  if (on) call("startPreview", e->startPreview()); else e->stopPreview();
}

}  // namespace

extern "C" {

/** Join the media channel, in the order of Calls.kt. Returns 0, or the library's error. */
int kw_join(const char* app_id, const char* token, const char* channel, unsigned uid, unsigned peer_uid, int video,
            int camera, int width, int height, const char* cam, const char* mic, const char* spk,
            const char* sdk_log, kw_event_cb on_event, kw_log_cb on_log) {
  std::lock_guard<std::mutex> hold(g_lock);
  if (g_engine) return -1000;
  g_event = on_event;
  g_log = on_log;
  g_peer = peer_uid;
  g_video = video != 0;
  IRtcEngine* e = createAgoraRtcEngine();
  if (!e) { logf("native: the engine could not be created"); return -1001; }
  int build = 0;
  logf("native: Agora library %s (build %d), video %d, camera %d, size %dx%d", e->getVersion(&build), build, video, camera,
       width, height);
  RtcEngineContext ctx;
  ctx.appId = app_id;
  ctx.eventHandler = &g_handler;
  if (sdk_log && *sdk_log) ctx.logConfig.filePath = sdk_log;
  int r = e->initialize(ctx);
  if (r != 0) {
    logf("native: initialize returned %d", r);
    IRtcEngine::release();
    return r;
  }
  g_engine = e;
  call("hardware_encoding", e->setParameters("{\"che.hardware_encoding\":1}"));
  call("enable_sr", e->setParameters("{\"rtc.video.enable_sr\":{\"enabled\":false,\"mode\":2}}"));
  call("setAudioProfile", e->setAudioProfile(AUDIO_PROFILE_IOT));
  call(video ? "enableVideo" : "disableVideo", video ? e->enableVideo() : e->disableVideo());
  call("setChannelProfile", e->setChannelProfile(CHANNEL_PROFILE_LIVE_BROADCASTING));
  call("setClientRole", e->setClientRole(CLIENT_ROLE_BROADCASTER));
  devices(e, video != 0, cam, mic, spk);
  if (video) {
    VideoEncoderConfiguration cfg(width, height, 10, 200, ORIENTATION_MODE_FIXED_PORTRAIT);
    cfg.minBitrate = 100;
    call("setVideoEncoderConfiguration", e->setVideoEncoderConfiguration(cfg));
    canvases(e);
    set_camera(e, camera != 0);
  }
  call("maxVideoPayload", e->setParameters("{\"che.video.maxVideoPayload\":1200}"));
  r = e->joinChannel(token, channel, "", uid);
  logf("native: joinChannel returned %d", r);
  return r;
}

void kw_set_camera(int on) {
  std::lock_guard<std::mutex> hold(g_lock);
  if (g_engine) { set_camera(g_engine, on != 0); logf("native: camera %s", on ? "on" : "off"); }
}

/** Move the running call to the devices now chosen (names; empty for the default ones). */
void kw_devices(const char* cam, const char* mic, const char* spk) {
  std::lock_guard<std::mutex> hold(g_lock);
  if (g_engine) devices(g_engine, g_video, cam, mic, spk);
}

void kw_set_microphone(int on) {
  std::lock_guard<std::mutex> hold(g_lock);
  if (g_engine) { call("muteLocalAudioStream", g_engine->muteLocalAudioStream(!on)); logf("native: microphone %s", on ? "on" : "off"); }
}

/** Where the lines for call.log go; before anything else. */
void kw_set_log(kw_log_cb on_log) { g_log = on_log; }

/** Main thread: put the picture windows (children of the app's window) where the page has its boxes. */
void kw_views_place(void* parent, int show_remote, int rx, int ry, int rw, int rh, int show_local, int lx, int ly, int lw, int lh) {
  place(g_remote_view, (HWND)parent, show_remote, rx, ry, rw, rh);
  place(g_local_view, (HWND)parent, show_local, lx, ly, lw, lh);  // after the other one: on top of it
}

/** Main thread, after kw_leave: remove the picture windows. */
void kw_views_remove() {
  HWND r = g_remote_view.exchange(nullptr), l = g_local_view.exchange(nullptr);
  if (r) DestroyWindow(r);
  if (l) DestroyWindow(l);
}

/** Give the running call the picture windows made since it started. */
void kw_canvases() {
  std::lock_guard<std::mutex> hold(g_lock);
  if (g_engine) canvases(g_engine);
}

/** End the media and tear the engine down. Blocks until the library is done. */
void kw_leave() {
  IRtcEngine* e;
  {
    std::lock_guard<std::mutex> hold(g_lock);
    e = g_engine;
    g_engine = nullptr;
    g_remote_set = g_local_set = nullptr;
  }
  if (!e) return;
  e->stopPreview();
  e->leaveChannel();
  IRtcEngine::release();
  logf("native: left, engine released");
}

}  // extern "C"
