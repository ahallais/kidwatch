// The Windows program's side of window.KidNative (on the Portal the Android code provides it): calls,
// the ring, the chime, and the "Camera and sound" box. Loaded before app.js.
// The media of a call is done by Agora's native library in the Rust side (src-tauri/native/agora_shim.cpp,
// src-tauri/src/nativecall.rs), as on the Portal. It draws the pictures itself, into windows laid over
// #call-remote and #call-local: this page only says where those boxes are, and passes on what happens.
(function () {
  if (window.KidNative) return; // the Portal: the Android code does all this

  let inCall = false;      // a call's media is running (or starting) in the native side
  let run = 0;             // changes at each join and leave: stale async steps stop
  let ringTimer = null, audio = null;

  // Which camera ("cam"), microphone ("mic") and speaker ("spk"): chosen in the "Camera and sound" box and
  // kept between runs. Empty: the one Windows uses by default.
  const KINDS = { cam: "videoinput", mic: "audioinput", spk: "audiooutput" };
  function chosen(k) {
    try { return localStorage.getItem("kw-" + k) || ""; } catch (e) { return ""; }
  }
  function invoke(cmd, args) { return window.__TAURI__.core.invoke(cmd, args); }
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
    try { invoke("call_log", { line: line }).catch(() => {}); } catch (e) { /* no app around */ }
  }

  function emit(type, code) {
    if (window.onKidCall) window.onKidCall({ type: type, code: code });
  }

  /**
   * The names of the chosen devices, by which the native library finds them ("" for the default ones).
   * The list in the box comes from the browser, whose device ids mean nothing to the library.
   */
  async function chosenNames() {
    const out = { cam: "", mic: "", spk: "" };
    try {
      const all = await navigator.mediaDevices.enumerateDevices();
      Object.keys(KINDS).forEach((k) => {
        const id = chosen(k);
        const d = id && all.filter((x) => x.kind === KINDS[k] && x.deviceId === id)[0];
        // "HD Webcam (046d:0825)": without the USB ids the browser adds
        if (d && d.label) out[k] = d.label.replace(/\s*\([0-9a-f]{4}:[0-9a-f]{4}\)\s*$/i, "");
      });
    } catch (e) { /* the default devices, then */ }
    return out;
  }

  const box = document.getElementById("media");

  /** Tell the native side where the two pictures go (real pixels), or that they are out of sight. */
  let placed = "";
  function placeViews() {
    if (!inCall) return;
    const rect = (id) => {
      const el = document.getElementById(id);
      // Under the "Camera and sound" box the pictures would cover it: out of sight meanwhile.
      if (!el || el.hidden || document.getElementById("call-video").hidden || (box && !box.hidden)) return null;
      const r = el.getBoundingClientRect(), k = window.devicePixelRatio || 1;
      if (r.width < 2 || r.height < 2) return null;
      return [Math.round(r.left * k), Math.round(r.top * k), Math.round(r.width * k), Math.round(r.height * k)];
    };
    const args = { remote: rect("call-remote"), local: rect("call-local") };
    const key = JSON.stringify(args);
    if (key === placed) return;
    placed = key;
    invoke("native_call_views", args).catch(() => {});
  }
  window.addEventListener("resize", placeViews);
  if (window.ResizeObserver) new ResizeObserver(placeViews).observe(document.getElementById("call-video"));

  /** Join the media channel. `info`: what call_start / call_answer gave, plus width, height and camera. */
  async function join(info) {
    leave();
    const mine = ++run;
    inCall = true;
    placed = "";
    if (info.talk_type !== 0) {
      document.getElementById("call-video").hidden = false;
      document.getElementById("call-local").hidden = info.camera === false;
      placeViews();
    }
    try {
      const names = await chosenNames();
      if (mine !== run) return;
      log("call", { video: info.talk_type !== 0, size: { width: info.width, height: info.height }, channel: info.channel, uid: info.uid, peer: info.peer_uid, devices: names });
      await invoke("native_call_join", { info: Object.assign({}, info, { cam_name: names.cam, mic_name: names.mic, spk_name: names.spk }) });
    } catch (e) {
      if (mine !== run) return;
      log("call failed", String(e && e.message || e));
      emit("error", "native");
    }
  }

  function leave() {
    run++;
    if (inCall) {
      inCall = false;
      log("leave");
      invoke("native_call_leave").catch(() => {});
    }
    const el = document.getElementById("call-video");
    if (el) el.hidden = true;
  }

  // What the native side reports: joined, peer-joined, peer-left, lost, error.
  try {
    window.__TAURI__.event.listen("kidcall", (e) => { if (inCall) emit(e.payload.type, e.payload.code); });
  } catch (e) { /* no app around */ }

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
  const NAMES = { cam: "Camera", mic: "Microphone", spk: "Speaker" };
  function note(text) { document.getElementById("media-note").textContent = text || ""; }

  /** Windows gives the names of the devices only once the camera and microphone are allowed: ask. */
  async function unlock() {
    // Not the camera during a call: the call has it.
    const tries = inCall ? [{ audio: true }] : [{ audio: true, video: true }, { audio: true }, { video: true }];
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
    if (ask && all.some((d) => d.kind !== "audiooutput" && !d.label)) {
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
      if (k === "spk") await sink();
      if (inCall) {
        const names = await chosenNames();
        await invoke("native_call_devices", { cam: names.cam, mic: names.mic, spk: names.spk });
      } else if (k === "spk") {
        ding(); // to hear where the sound now comes out
      }
    } catch (e) {
      console.error("device", e);
      note("The " + NAMES[k].toLowerCase() + " could not be changed.");
    }
  }

  if (box && navigator.mediaDevices && navigator.mediaDevices.enumerateDevices) {
    const open = () => {
      box.hidden = false;
      placeViews();
      fill(true).catch((e) => { console.error("devices", e); note("The devices could not be listed."); });
    };
    const close = () => { box.hidden = true; placeViews(); };
    ["media-btn", "call-media"].forEach((id) => {
      const b = document.getElementById(id);
      b.hidden = false;
      b.addEventListener("click", open);
    });
    document.getElementById("media-close").addEventListener("click", close);
    box.addEventListener("click", (ev) => { if (ev.target === box) close(); });
    Object.keys(KINDS).forEach((k) => {
      document.getElementById("media-" + k).addEventListener("change", (ev) => choose(k, ev.target.value));
    });
    navigator.mediaDevices.addEventListener("devicechange", () => {
      if (!box.hidden) fill(false).catch(() => {});
    });
  }

  window.KidNative = {
    web: true,               // a desktop window, not the Portal
    log: log,                // a line for call.log
    source: chosen,          // "cam", "mic" or "spk": the id of the chosen device, "" for the default one
    chime: chime,
    badge: badge,
    attach: function () {},
    setInCall: function () {},
    canCall: function () { return true; }, // Windows asks when the camera or microphone is first used
    ring: ring,
    join: function (json) { join(JSON.parse(json)); },
    leave: leave,
    setMicrophone: function (on) { if (inCall) invoke("native_call_microphone", { on: on }).catch(() => {}); },
    setCamera: function (on) {
      if (!inCall) return;
      invoke("native_call_camera", { on: on }).catch(() => {});
      document.getElementById("call-local").hidden = !on;
      placeViews();
    },
  };
})();
