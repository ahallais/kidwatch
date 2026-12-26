package fr.hallais.kidwatch

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.media.MediaRecorder
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.SurfaceView
import android.view.TextureView
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.media.RingtoneManager
import android.webkit.JavascriptInterface
import android.webkit.WebView
import android.widget.FrameLayout
import java.io.File
import org.json.JSONObject

class MainActivity : TauriActivity() {
  private var webView: WebView? = null
  private var videoLayer: FrameLayout? = null
  var remoteView: SurfaceView? = null
    private set
  var localView: TextureView? = null
    private set

  private val idleHandler = Handler(Looper.getMainLooper())
  private val goHome = Runnable {
    startActivity(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
  }
  private var visible = false
  private var inCall = false
  private var recorder: MediaRecorder? = null
  private val voiceFile get() = File(cacheDir, "voice.amr")

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    // A call must be able to light the screen up and show over the lock screen.
    if (Build.VERSION.SDK_INT >= 27) {
      setShowWhenLocked(true)
      setTurnScreenOn(true)
    }
    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    findViewById<View>(android.R.id.content).setBackgroundColor(Color.rgb(0x0f, 0x14, 0x20))
    // Creates /sdcard/Android/data/<package>/files, where a session file can be dropped with adb.
    getExternalFilesDir(null)

    val wanted = arrayOf(Manifest.permission.RECORD_AUDIO, Manifest.permission.CAMERA)
      .filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
    if (wanted.isNotEmpty()) requestPermissions(wanted.toTypedArray(), 1)

    val service = Intent(this, CallService::class.java)
    if (Build.VERSION.SDK_INT >= 26) startForegroundService(service) else startService(service)
    Calls.activity = this
  }

  override fun onWebViewCreate(webView: WebView) {
    this.webView = webView
    webView.addJavascriptInterface(Bridge(), "KidNative")
  }

  /** Hand a call event (JSON) to the page. */
  fun toPage(json: String) {
    runOnUiThread { webView?.evaluateJavascript("window.onKidCall && window.onKidCall($json)", null) }
  }

  override fun onResume() {
    super.onResume()
    visible = true
    restartIdleTimer()
  }

  override fun onPause() {
    visible = false
    restartIdleTimer()
    super.onPause()
  }

  /** Every touch or key press starts the wait over. */
  override fun onUserInteraction() {
    super.onUserInteraction()
    restartIdleTimer()
  }

  /** Return to the Portal's home screen after a while without a touch, never during a call. */
  private fun restartIdleTimer() {
    idleHandler.removeCallbacks(goHome)
    if (visible && !inCall) idleHandler.postDelayed(goHome, IDLE_HOME_MS)
  }

  override fun onDestroy() {
    idleHandler.removeCallbacks(goHome)
    if (Calls.activity === this) {
      Calls.leave()
      Calls.activity = null
    }
    super.onDestroy()
  }

  /** What the page can call. */
  inner class Bridge {
    /** The Rust core's loopback port, once the page is up. */
    @JavascriptInterface
    fun attach(port: Int) {
      Calls.attach(applicationContext, port)
    }

    /** Whether a call is ringing, being placed or running. */
    @JavascriptInterface
    fun setInCall(on: Boolean) {
      runOnUiThread {
        if (inCall != on) {
          inCall = on
          restartIdleTimer()
        }
      }
    }

    @JavascriptInterface
    fun ring(on: Boolean) {
      Calls.ring(applicationContext, on)
    }

    /** A new chat message: the system's notification sound, once. */
    @JavascriptInterface
    fun chime() {
      if (inCall) return
      try {
        val uri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION) ?: return
        RingtoneManager.getRingtone(applicationContext, uri)?.play()
      } catch (e: Exception) {
        // no sound, then
      }
    }

    /** Whether the microphone and, for a video call, the camera may be used. Asks when they may not. */
    @JavascriptInterface
    fun canCall(video: Boolean): Boolean {
      val needed = (if (video) arrayOf(Manifest.permission.RECORD_AUDIO, Manifest.permission.CAMERA) else arrayOf(Manifest.permission.RECORD_AUDIO))
        .filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
      if (needed.isEmpty()) return true
      runOnUiThread { requestPermissions(needed.toTypedArray(), 1) }
      return false
    }

    /** Join the media channel; see [Calls.join]. */
    @JavascriptInterface
    fun join(info: String) {
      runOnUiThread { Calls.join(this@MainActivity, JSONObject(info)) }
    }

    @JavascriptInterface
    fun leave() {
      runOnUiThread { Calls.leave() }
    }

    @JavascriptInterface
    fun setCamera(on: Boolean) {
      runOnUiThread { Calls.setCamera(on) }
    }

    @JavascriptInterface
    fun setMicrophone(on: Boolean) {
      Calls.setMicrophone(on)
    }

    @JavascriptInterface
    fun switchCamera() {
      Calls.switchCamera()
    }

    /**
     * Starts recording a voice message in the format the watch plays (AMR-NB, 8 kHz mono, 5.15 kbit/s,
     * as the phone app does). Answers "" when recording, else why not: "permission", "busy" or "error".
     */
    @JavascriptInterface
    fun voiceStart(): String {
      if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
        runOnUiThread { requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1) }
        return "permission"
      }
      synchronized(this@MainActivity) {
        if (inCall || recorder != null) return "busy"
        val r = MediaRecorder()
        return try {
          voiceFile.delete()
          r.setAudioSource(MediaRecorder.AudioSource.MIC)
          r.setOutputFormat(MediaRecorder.OutputFormat.AMR_NB)
          r.setAudioEncoder(MediaRecorder.AudioEncoder.AMR_NB)
          r.setAudioChannels(1)
          r.setAudioEncodingBitRate(5150)
          r.setAudioSamplingRate(8000)
          r.setOutputFile(voiceFile.absolutePath)
          r.prepare()
          r.start()
          recorder = r
          ""
        } catch (e: Exception) {
          r.release()
          "error"
        }
      }
    }

    /** Ends the recording. Answers the file's path, or "" when nothing usable was recorded or [keep] is false. */
    @JavascriptInterface
    fun voiceStop(keep: Boolean): String {
      synchronized(this@MainActivity) {
        val r = recorder ?: return ""
        recorder = null
        // stop() throws when no audio was captured yet.
        val ok = try { r.stop(); true } catch (e: Exception) { false }
        r.release()
        if (ok && keep && voiceFile.length() > 6) return voiceFile.absolutePath
        voiceFile.delete()
        return ""
      }
    }
  }

  private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

  /** Show or hide the video views. They cover the page except the bottom control strip. */
  fun showVideo(on: Boolean) {
    if (!on) {
      videoLayer?.let { (it.parent as? ViewGroup)?.removeView(it) }
      videoLayer = null
      remoteView = null
      localView = null
      return
    }
    if (videoLayer != null) return
    val layer = FrameLayout(this)
    layer.setBackgroundColor(Color.BLACK)
    val remote = SurfaceView(this)
    layer.addView(remote, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT, Gravity.CENTER))
    val local = TextureView(this)
    val lp = FrameLayout.LayoutParams(dp(180), dp(240), Gravity.TOP or Gravity.END)
    lp.setMargins(dp(16), dp(16), dp(16), dp(16))
    layer.addView(local, lp)
    val root = findViewById<ViewGroup>(android.R.id.content)
    val params = FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
    params.bottomMargin = dp(CONTROL_STRIP_DP)
    root.addView(layer, params)
    videoLayer = layer
    remoteView = remote
    localView = local
  }

  fun showLocal(on: Boolean) {
    runOnUiThread { localView?.visibility = if (on) View.VISIBLE else View.INVISIBLE }
  }

  companion object {
    /** Height of the page's control strip under the video, in dp (= CSS px). */
    const val CONTROL_STRIP_DP = 96

    /** Time without a touch before going back to the home screen. */
    const val IDLE_HOME_MS = 20 * 60 * 1000L
  }
}
