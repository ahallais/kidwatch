// Calls where there is no Android code (the Windows program): the same interface as window.KidNative,
// done with the Agora web SDK and the camera and microphone of the computer. Loaded before app.js.
(function () {
  if (window.KidNative) return; // the Portal: the Android code does all this

  let sdk = null;          // promise of the loaded SDK
  let client = null, mic = null, cam = null;
  let run = 0;             // changes at each join and leave: stale async steps stop
  let peerUid = 0, size = { width: 240, height: 240 };
  let ringTimer = null, audio = null;
  let remoteAudio = null;  // the watch's sound in the running call

  // Which camera ("cam"), microphone ("mic") and speaker ("spk"): chosen in the "Camera and sound" box and
  // kept between runs. Empty: the one Windows uses by default.
  const KINDS = { cam: "videoinput", mic: "audioinput", spk: "audiooutput" };
  function chosen(k) {
    try { return localStorage.getItem("kw-" + k) || ""; } catch (e) { return ""; }
  }
  /** make(id) with the chosen device, and with the default one when that one is gone (unplugged). */
  async function withChosen(k, make) {
    const id = chosen(k);
    if (id) {
      try { return await make(id); } catch (e) {
        if (/PERMISSION_DENIED|NotAllowed/i.test((e && (e.code || e.name)) || "")) throw e;
      }
    }
    return make("");
  }
  /** The context of the ring and the chime, playing on the chosen speaker. */
  function sound() {
    if (!audio) {
      audio = new (window.AudioContext || window.webkitAudioContext)();
      sink();
    }
    audio.resume();
    return audio;
  }
  function sink() {
    if (!audio || !audio.setSinkId) return Promise.resolve();
    return audio.setSinkId(chosen("spk")).catch(() => audio.setSinkId("").catch(() => {}));
  }

  // What happens in a call goes to call.log beside the session file (and to the console).
  function log() {
    const parts = Array.prototype.map.call(arguments, (a) => {
      if (a instanceof Error || (a && a.code && a.message)) return (a.code || a.name) + ": " + a.message;
      if (a && typeof a === "object") { try { return JSON.stringify(a); } catch (e) { return String(a); } }
      return String(a);
    });
    const line = new Date().toISOString() + " " + parts.join(" ");
    console.log("call", line);
    try { window.__TAURI__.core.invoke("call_log", { line: line }).catch(() => {}); } catch (e) { /* no app around */ }
  }
  let statsTimer = null;
  /** Every few seconds: what is sent and received, with the codecs. */
  // The connections the SDK opens, to read what it does not report itself: which encoder makes our
  // picture, in which H.264 profile, and how often the other side asks for a whole picture again
  // (pli, fir: it goes on asking when it cannot decode what it gets).
  const peers = [];
  if (window.RTCPeerConnection) {
    const Real = window.RTCPeerConnection;
    const Kept = function (a, b) {
      const pc = new Real(a, b);
      peers.push(pc);
      if (peers.length > 8) peers.shift();
      return pc;
    };
    Kept.prototype = Real.prototype;
    Object.setPrototypeOf(Kept, Real);
    window.RTCPeerConnection = Kept;
  }
  async function sending() {
    const out = [];
    for (const pc of peers) {
      if (pc.connectionState === "closed") continue;
      const all = await pc.getStats();
      all.forEach((r) => {
        if (r.type !== "outbound-rtp" || r.kind !== "video") return;
        const codec = r.codecId && all.get(r.codecId);
        out.push({
          encoder: r.encoderImplementation, hardware: r.powerEfficientEncoder,
          codec: codec && codec.mimeType, format: codec && codec.sdpFmtpLine,
          frames: r.framesEncoded, keyFrames: r.keyFramesEncoded,
          pli: r.pliCount, fir: r.firCount, nack: r.nackCount,
          limited: r.qualityLimitationReason, mode: r.scalabilityMode,
        });
      });
    }
    return out;
  }
  function watchStats(c) {
    clearInterval(statsTimer);
    let n = 0;
    statsTimer = setInterval(() => {
      if (c !== client) { clearInterval(statsTimer); return; }
      // Often at first, then now and then.
      if (++n > 6 && n % 6) return;
      sending().then((s) => { if (c === client && s.length) log("sending", s); }).catch((e) => log("sending failed", e));
      try {
        log("stats", {
          state: c.connectionState,
          remote: c.remoteUsers.map((u) => ({ uid: u.uid, audio: u.hasAudio, video: u.hasVideo, gotAudio: !!u.audioTrack, gotVideo: !!u.videoTrack })),
          inAudio: c.getRemoteAudioStats(), inVideo: c.getRemoteVideoStats(),
          outAudio: c.getLocalAudioStats(), outVideo: c.getLocalVideoStats(),
        });
      } catch (e) { log("stats failed", e); }
    }, 5000);
  }

  function emit(type, code) {
    if (window.onKidCall) window.onKidCall({ type: type, code: code });
  }
  function loadSdk() {
    if (!sdk) {
      sdk = new Promise((ok, fail) => {
        const s = document.createElement("script");
        s.src = "vendor/agora-rtc.min.js";
        s.onload = () => {
          const rtc = window.AgoraRTC;
          rtc.setLogLevel(2);
          // The SDK's own warnings and errors go to the call log too.
          ["warn", "error"].forEach((k) => {
            const was = console[k].bind(console);
            console[k] = function () {
              was.apply(null, arguments);
              if (client) log("sdk " + k, Array.prototype.slice.call(arguments).map((a) => String(a && a.message || a)).join(" ").slice(0, 1500));
            };
          });
          rtc.onAutoplayFailed = () => log("sound blocked until the window is clicked");
          ok(rtc);
        };
        s.onerror = () => { sdk = null; fail(new Error("sdk")); };
        document.head.appendChild(s);
      });
    }
    return sdk;
  }
  function show(video) {
    document.getElementById("call-video").hidden = !video;
    document.getElementById("call-local").hidden = !cam;
  }
  async function startCamera(rtc, mine) {
    const cfg = { encoderConfig: { width: size.width, height: size.height, frameRate: 10, bitrateMin: 100, bitrateMax: 200 } };
    const t = await withChosen("cam", (id) => rtc.createCameraVideoTrack(id ? Object.assign({ cameraId: id }, cfg) : cfg));
    if (mine !== run) { t.close(); return; }
    cam = t;
    const got = t.getMediaStreamTrack().getSettings();
    log("camera", t.getTrackLabel(), got.width + "x" + got.height, "asked", size.width + "x" + size.height);
    t.play("call-local", { fit: "cover", mirror: true });
    show(true);
    await client.publish(t);
    log("camera published");
  }
  function why(e) {
    const n = (e && (e.code || e.name)) || "";
    if (/PERMISSION_DENIED|NotAllowed/i.test(n)) return "camera or microphone refused";
    if (/DEVICE_NOT_FOUND|NotFound/i.test(n)) return "no camera or microphone";
    return n || "unknown";
  }

  async function join(info) {
    leave();
    const mine = ++run;
    const video = info.talk_type !== 0;
    let joined = false;
    peerUid = Number(info.peer_uid);
    size = { width: info.width || 240, height: info.height || 240 };
    try {
      const rtc = await loadSdk();
      if (mine !== run) return;
      // The watch speaks G.722 and H.264 (seen in the Portal's Agora log: audio codec 9, video
      // codec 2; the Android code gets there with audio profile 6). The web SDK's default is Opus,
      // and 4.25.0 drops every other audio codec before it looks at `audioCodec`: in
      // vendor/agora-rtc.min.js `filterAudioCodec:["opus"]` was changed to `["opus","g722"]`.
      // "Picture sent" in the "Camera and sound" box: VP8 is there to find out what the watch can show.
      const codec = chosen("vid") === "vp8" ? "vp8" : "h264";
      const c = rtc.createClient({ mode: "live", codec: codec, audioCodec: "g722" });
      client = c;
      log("call", { sdk: rtc.VERSION, video: video, codec: codec, size: size, channel: info.channel, uid: info.uid, peer: peerUid, agent: navigator.userAgent });
      c.on("user-joined", (u) => { log("joined:", u.uid); if (Number(u.uid) === peerUid) emit("peer-joined"); });
      c.on("user-left", (u, reason) => { log("left:", u.uid, reason); if (Number(u.uid) === peerUid) emit("peer-left"); });
      c.on("user-unpublished", (u, kind) => log("unpublished:", u.uid, kind));
      c.on("exception", (e) => log("exception", e));
      c.on("is-using-cloud-proxy", (on) => log("cloud proxy:", on));
      c.on("join-fallback-to-proxy", (server) => log("join through proxy", server));
      c.on("media-reconnect-start", (uid) => log("media reconnecting:", uid));
      c.on("media-reconnect-end", (uid) => log("media reconnected:", uid));
      c.on("user-published", async (u, kind) => {
        log("published:", u.uid, kind);
        try {
          await c.subscribe(u, kind);
          log("subscribed:", u.uid, kind);
          if (mine !== run) return;
          if (kind === "video") u.videoTrack.play("call-remote", { fit: "contain" });
          else {
            remoteAudio = u.audioTrack;
            const spk = chosen("spk");
            if (spk) await remoteAudio.setPlaybackDevice(spk).catch(() => {});
            remoteAudio.play();
          }
        } catch (e) { log("subscribe failed:", u.uid, kind, e); }
      });
      c.on("connection-state-change", (now, before, reason) => {
        log("connection", before, "->", now, reason || "");
        if (mine === run && joined && now === "DISCONNECTED" && reason !== "LEAVE") emit("lost");
      });
      await c.setClientRole("host");
      await c.join(info.app_id, info.channel, info.token, Number(info.uid));
      if (mine !== run) return;
      joined = true;
      log("in the channel");
      watchStats(c);
      show(video);
      emit("joined");
      const m = await withChosen("mic", (id) => rtc.createMicrophoneAudioTrack(id ? { microphoneId: id } : {}));
      if (mine !== run) { m.close(); return; }
      mic = m;
      await c.publish(m);
      log("microphone published", m.getTrackLabel());
      if (video && info.camera !== false) await startCamera(rtc, mine);
    } catch (e) {
      if (mine !== run) return;
      log("call failed", e);
      emit("error", why(e));
    }
  }

  function leave() {
    run++;
    const c = client, m = mic, v = cam;
    client = mic = cam = remoteAudio = null;
    clearInterval(statsTimer);
    if (c) log("leave");
    if (m) m.close();
    if (v) v.close();
    if (c) { c.removeAllListeners(); c.leave().catch(() => {}); }
    const el = document.getElementById("call-video");
    if (el) el.hidden = true;
  }

  // A plain two-tone ring, and the window asks for attention.
  function ring(on) {
    clearInterval(ringTimer);
    ringTimer = null;
    if (!on) return;
    const beep = () => {
      try {
        const audio = sound();
        [0, 0.25].forEach((at, i) => {
          const o = audio.createOscillator(), g = audio.createGain();
          o.frequency.value = i ? 660 : 880;
          g.gain.value = 0.15;
          o.connect(g); g.connect(audio.destination);
          o.start(audio.currentTime + at);
          o.stop(audio.currentTime + at + 0.2);
        });
      } catch (e) { /* no sound device */ }
    };
    beep();
    ringTimer = setInterval(beep, 1500);
    try {
      const w = window.__TAURI__.window.getCurrentWindow();
      w.unminimize().catch(() => {});
      w.setFocus().catch(() => {});
      w.requestUserAttention(1).catch(() => {});
    } catch (e) { /* not in the app window */ }
  }

  // A new chat message: a short rising two-tone, and the taskbar button asks for attention.
  function chime() {
    ding();
    try {
      if (!document.hasFocus()) window.__TAURI__.window.getCurrentWindow().requestUserAttention(2).catch(() => {});
    } catch (e) { /* not in the app window */ }
  }
  function ding() {
    try {
      const audio = sound();
      [[784, 0], [1047, 0.16]].forEach((n) => {
        const o = audio.createOscillator(), g = audio.createGain();
        const t = audio.currentTime + n[1];
        o.type = "sine";
        o.frequency.value = n[0];
        g.gain.setValueAtTime(0.0001, t);
        g.gain.exponentialRampToValueAtTime(0.2, t + 0.02);
        g.gain.exponentialRampToValueAtTime(0.0001, t + 0.45);
        o.connect(g); g.connect(audio.destination);
        o.start(t);
        o.stop(t + 0.5);
      });
    } catch (e) { /* no sound device */ }
  }

  // The number of unread messages, in the window title (and so in the taskbar).
  function badge(n) {
    try {
      window.__TAURI__.window.getCurrentWindow().setTitle((n ? "(" + n + ") " : "") + "KidWatch").catch(() => {});
    } catch (e) { /* not in the app window */ }
  }

  // ---------------------------------------------------------------- the "Camera and sound" box
  const box = document.getElementById("media");
  const NAMES = { cam: "Camera", mic: "Microphone", spk: "Speaker" };
  function note(text) { document.getElementById("media-note").textContent = text || ""; }

  /** Windows gives the names of the devices only once the camera and microphone are allowed: ask. */
  async function unlock() {
    const tries = [{ audio: true, video: true }, { audio: true }, { video: true }];
    for (let i = 0; i < tries.length; i++) {
      try {
        (await navigator.mediaDevices.getUserMedia(tries[i])).getTracks().forEach((t) => t.stop());
        if (i < 2) return; // the microphone at least; then the camera alone is of no more use
      } catch (e) { /* refused, or there is none: the next try */ }
    }
  }
  let filling = 0;
  async function fill(ask) {
    const mine = ++filling;
    let all = await navigator.mediaDevices.enumerateDevices();
    if (ask && !mic && !cam && all.some((d) => d.kind !== "audiooutput" && !d.label)) {
      await unlock();
      all = await navigator.mediaDevices.enumerateDevices();
    }
    if (mine !== filling) return;
    Object.keys(KINDS).forEach((k) => {
      const sel = document.getElementById("media-" + k);
      const want = chosen(k);
      let found = false, n = 0;
      while (sel.firstChild) sel.removeChild(sel.firstChild);
      sel.appendChild(new Option("Windows default", ""));
      all.forEach((d) => {
        // "default" and "communications" are the Windows choices again, not devices of their own
        if (d.kind !== KINDS[k] || !d.deviceId || d.deviceId === "default" || d.deviceId === "communications") return;
        n++;
        sel.appendChild(new Option(d.label || NAMES[k] + " " + n, d.deviceId));
        if (d.deviceId === want) found = true;
      });
      sel.value = found ? want : ""; // an unplugged one stays chosen, and is used again when it is back
    });
    note(all.some((d) => d.kind !== "audiooutput" && !d.label)
      ? "Allow the camera and the microphone to see their names." : "");
  }

  /** Keep the choice, and move a running call to it. */
  async function choose(k, id) {
    try { localStorage.setItem("kw-" + k, id); } catch (e) { /* only for this run, then */ }
    note("");
    try {
      if (k === "spk") {
        await sink();
        if (remoteAudio) await remoteAudio.setPlaybackDevice(id || "default");
        else ding(); // to hear where the sound now comes out
      } else if (k === "mic") {
        if (mic) await mic.setDevice(id || "default");
      } else if (cam) {
        let use = id;
        if (!use) {
          const first = (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.kind === "videoinput")[0];
          use = first && first.deviceId;
        }
        if (use) await cam.setDevice(use);
      }
    } catch (e) {
      console.error("device", e);
      note("The " + NAMES[k].toLowerCase() + " could not be changed (" + why(e) + ").");
    }
  }

  if (box && navigator.mediaDevices && navigator.mediaDevices.enumerateDevices) {
    const open = () => {
      box.hidden = false;
      fill(true).catch((e) => { console.error("devices", e); note("The devices could not be listed."); });
    };
    ["media-btn", "call-media"].forEach((id) => {
      const b = document.getElementById(id);
      b.hidden = false;
      b.addEventListener("click", open);
    });
    document.getElementById("media-close").addEventListener("click", () => { box.hidden = true; });
    box.addEventListener("click", (ev) => { if (ev.target === box) box.hidden = true; });
    Object.keys(KINDS).forEach((k) => {
      document.getElementById("media-" + k).addEventListener("change", (ev) => choose(k, ev.target.value));
    });
    const vid = document.getElementById("media-vid");
    vid.value = chosen("vid") === "vp8" ? "vp8" : "";
    vid.addEventListener("change", () => {
      try { localStorage.setItem("kw-vid", vid.value); } catch (e) { /* only for this run, then */ }
      note(client ? "Used from the next call." : "");
    });
    navigator.mediaDevices.addEventListener("devicechange", () => {
      if (!box.hidden) fill(false).catch(() => {});
    });
  }

  window.KidNative = {
    web: true,
    log: log,                // a line for call.log
    source: chosen,          // "cam", "mic" or "spk": the id of the chosen device, "" for the default one
    chime: chime,
    badge: badge,
    attach: function () {},
    setInCall: function () {},
    canCall: function () { return true; }, // the system asks when the camera or microphone is first used
    ring: ring,
    join: function (json) { join(JSON.parse(json)); },
    leave: leave,
    setMicrophone: function (on) { if (mic) mic.setMuted(!on).catch(() => {}); },
    setCamera: function (on) {
      const mine = run;
      if (cam) {
        cam.setEnabled(on).catch(() => {});
        document.getElementById("call-local").hidden = !on;
      } else if (on && client) {
        loadSdk().then((rtc) => startCamera(rtc, mine)).catch((e) => console.error("camera", e));
      }
    },
  };
  // Have the SDK ready before the first call.
  window.addEventListener("load", () => { loadSdk().catch(() => {}); });
})();
