package fr.hallais.kidwatch

import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.Ringtone
import android.media.RingtoneManager
import android.util.Log
import io.agora.rtc2.Constants
import io.agora.rtc2.IRtcEngineEventHandler
import io.agora.rtc2.RtcEngine
import io.agora.rtc2.RtcEngineConfig
import io.agora.rtc2.video.VideoCanvas
import io.agora.rtc2.video.VideoEncoderConfiguration
import java.io.BufferedReader
import java.io.InputStreamReader
import java.net.InetAddress
import java.net.Socket
import org.json.JSONObject

/**
 * The media side of a call (Agora RTC, set up like the watch's phone app does), and the ringing.
 * Signalling and call state are in the Rust core; the page drives this through [MainActivity.Bridge].
 */
object Calls {
  private const val TAG = "KidWatchCalls"

  @Volatile var activity: MainActivity? = null
  private var appContext: Context? = null
  private var engine: RtcEngine? = null
  private var peerUid = 0
  private var ringtone: Ringtone? = null
  @Volatile private var linkPort = 0

  /** Tell the page what happens: `{type: joined | peer-joined | peer-left | lost | error}`. */
  private fun emit(type: String, code: Int = 0) {
    activity?.toPage(JSONObject().put("type", type).put("code", code).toString())
  }

  private val handler = object : IRtcEngineEventHandler() {
    override fun onJoinChannelSuccess(channel: String?, uid: Int, elapsed: Int) {
      engine?.setEnableSpeakerphone(true)
      emit("joined")
    }

    override fun onUserJoined(uid: Int, elapsed: Int) {
      if (uid == peerUid) emit("peer-joined")
    }

    override fun onUserOffline(uid: Int, reason: Int) {
      if (uid == peerUid) emit("peer-left", reason)
    }

    override fun onConnectionLost() = emit("lost")

    override fun onError(err: Int) {
      Log.w(TAG, "engine error $err")
      // The errors after which the phone app gives up: join refused, bad app id or channel, token expired or wrong.
      if (err == 17 || err == 101 || err == 102 || err == 109 || err == 110) emit("error", err)
    }
  }

  /**
   * Join the media channel. `info` is what `call_start` / `call_answer` returned, plus `width`, `height`
   * (what the watch can show) and `camera` (false to start without sending our picture).
   * Runs on the main thread.
   */
  fun join(act: MainActivity, info: JSONObject) {
    leave()
    val video = info.getInt("talk_type") != 0
    val camera = video && info.optBoolean("camera", true)
    try {
      val config = RtcEngineConfig()
      config.mContext = act.applicationContext
      config.mAppId = info.getString("app_id")
      config.mEventHandler = handler
      val e = RtcEngine.create(config)
      engine = e
      peerUid = info.getInt("peer_uid")
      val uid = info.getInt("uid")
      e.setParameters("{\"che.hardware_encoding\":1}")
      e.setParameters("{\"rtc.video.enable_sr\":{\"enabled\":false,\"mode\":2}}")
      e.setAudioProfile(6)
      if (video) e.enableVideo() else e.disableVideo()
      e.setChannelProfile(Constants.CHANNEL_PROFILE_LIVE_BROADCASTING)
      e.setClientRole(Constants.CLIENT_ROLE_BROADCASTER)
      if (video) {
        val cfg = VideoEncoderConfiguration(
          VideoEncoderConfiguration.VideoDimensions(info.optInt("width", 240), info.optInt("height", 240)),
          VideoEncoderConfiguration.FRAME_RATE.FRAME_RATE_FPS_10,
          200,
          VideoEncoderConfiguration.ORIENTATION_MODE.ORIENTATION_MODE_FIXED_PORTRAIT
        )
        cfg.minBitrate = 100
        e.setVideoEncoderConfiguration(cfg)
        act.showVideo(true)
        act.remoteView?.let { e.setupRemoteVideo(VideoCanvas(it, Constants.RENDER_MODE_FIT, peerUid)) }
        act.localView?.let { e.setupLocalVideo(VideoCanvas(it, Constants.RENDER_MODE_HIDDEN, uid)) }
        setCamera(camera)
      }
      e.setParameters("{\"che.video.maxVideoPayload\":1200}")
      val r = e.joinChannel(info.getString("token"), info.getString("channel"), "", uid)
      if (r != 0) emit("error", r)
    } catch (ex: Exception) {
      Log.e(TAG, "cannot start the call", ex)
      leave()
      emit("error", -1)
    }
  }

  /** Send our picture or not. */
  fun setCamera(on: Boolean) {
    val e = engine ?: return
    e.enableLocalVideo(on)
    e.muteLocalVideoStream(!on)
    if (on) e.startPreview() else e.stopPreview()
    activity?.showLocal(on)
  }

  fun setMicrophone(on: Boolean) {
    engine?.muteLocalAudioStream(!on)
  }

  fun switchCamera() {
    engine?.switchCamera()
  }

  /** End the media. Like the phone app: tear the engine down, off the main thread since it blocks. */
  fun leave() {
    val e = engine ?: return
    engine = null
    activity?.showVideo(false)
    Thread {
      try {
        e.stopPreview()
        e.leaveChannel()
      } catch (_: Exception) {
      }
      RtcEngine.destroy()
    }.start()
  }

  // ------------------------------------------------------------------ ringing

  fun ring(ctx: Context, on: Boolean) {
    synchronized(this) {
      ringtone?.stop()
      ringtone = null
      if (!on) return
      try {
        val tone = RingtoneManager.getRingtone(ctx, RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE))
          ?: RingtoneManager.getRingtone(ctx, RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION))
          ?: return
        tone.audioAttributes = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE).build()
        if (android.os.Build.VERSION.SDK_INT >= 28) tone.isLooping = true
        tone.play()
        ringtone = tone
      } catch (ex: Exception) {
        Log.w(TAG, "cannot ring", ex)
      }
    }
  }

  /**
   * Listen to the Rust core on its loopback port. It says `ring` when the watch calls, also while the
   * page sleeps in the background: come to the front and ring. `stop` ends the ringing.
   */
  fun attach(ctx: Context, port: Int) {
    appContext = ctx.applicationContext
    if (port <= 0 || port == linkPort) return
    linkPort = port
    Thread {
      while (linkPort == port) {
        try {
          Socket(InetAddress.getByName("127.0.0.1"), port).use { s ->
            val lines = BufferedReader(InputStreamReader(s.getInputStream()))
            while (true) {
              val line = lines.readLine() ?: break
              val c = appContext ?: continue
              when (line.trim()) {
                "ring" -> {
                  c.startActivity(Intent(c, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT))
                  ring(c, true)
                }
                "stop" -> ring(c, false)
              }
            }
          }
        } catch (ex: Exception) {
          Log.w(TAG, "link to the core lost: $ex")
        }
        Thread.sleep(2000)
      }
    }.start()
  }
}
