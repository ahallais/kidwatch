// KidWatch front-end: plain JS, talks to the Rust side through Tauri commands.
// Kept to syntax an older Android System WebView understands (Portal+ runs Android 9).
const invoke = window.__TAURI__.core.invoke;
const $ = (id) => document.getElementById(id);

const REFRESH_MS = 60000;
let devices = [];
let current = null;        // selected device_id
let myQid = null;
let lastMsgId = 0;
let timers = [];

function clear(el) { while (el.firstChild) el.removeChild(el.firstChild); }
function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}
function when(ms) {
  if (!ms) return "–";
  const d = new Date(ms);
  const sameDay = d.toDateString() === new Date().toDateString();
  const t = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return sameDay ? t : d.toLocaleDateString() + " " + t;
}

// ---------------------------------------------------------------- map
const map = L.map("map", { zoomControl: true }).setView([16, 106], 5);
L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", {
  maxZoom: 19,
  attribution: "© OpenStreetMap contributors",
}).addTo(map);
window.addEventListener("resize", () => map.invalidateSize());
let marker = null, circle = null, track = null, dots = null;

function showPosition(p) {
  if (!p) return;
  const ll = [p.lat, p.lng];
  if (!marker) marker = L.marker(ll).addTo(map);
  else marker.setLatLng(ll);
  if (!circle) circle = L.circle(ll, { radius: p.rad || 0, color: "#38bdf8", weight: 1, fillOpacity: 0.15 }).addTo(map);
  else circle.setLatLng(ll).setRadius(p.rad || 0);
  if (!track) map.setView(ll, Math.max(map.getZoom(), 16));

  $("pos-addr").textContent = p.label || p.addr || p.poi || (p.lat.toFixed(5) + ", " + p.lng.toFixed(5));
  $("pos-time").textContent = when(p.locate_time);
  $("pos-rad").textContent = p.rad != null ? p.rad : "–";
  const bat = p.b_r;
  $("pos-bat").textContent = bat != null ? bat + "%" : "–";
  const bar = $("pos-bat-bar");
  bar.style.width = (bat || 0) + "%";
  bar.classList.toggle("low", bat != null && bat <= 20);
}

// ---------------------------------------------------------------- helpers
function status(msg, isErr) {
  const s = $("status");
  s.textContent = msg || "";
  s.classList.toggle("err", !!isErr);
}

async function call(cmd, args) {
  try {
    return await invoke(cmd, args || {});
  } catch (e) {
    const err = e && typeof e === "object" ? e : { message: String(e) };
    if (err.auth) showLogin("Your session has expired, please sign in again.");
    throw err;
  }
}

function busy(btn, on, label) {
  if (!btn.dataset.label) btn.dataset.label = btn.textContent;
  btn.disabled = on;
  btn.textContent = on ? label : btn.dataset.label;
}

// ---------------------------------------------------------------- sign in
function showLogin(msg) {
  timers.forEach(clearInterval);
  timers = [];
  $("cc").value = localStorage.getItem("cc") || $("cc").value;
  $("phone").value = localStorage.getItem("phone") || "";
  $("login").hidden = false;
  $("login-error").textContent = msg || "";
}

$("login-form").addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const btn = $("login-btn");
  busy(btn, true, "Signing in…");
  $("login-error").textContent = "";
  try {
    const s = await call("login", { countryCode: $("cc").value, phone: $("phone").value, password: $("password").value });
    localStorage.setItem("cc", $("cc").value);
    localStorage.setItem("phone", $("phone").value);
    $("password").value = "";
    $("login").hidden = true;
    document.activeElement && document.activeElement.blur();
    await start(s);
  } catch (e) {
    $("login-error").textContent = e.message;
  } finally {
    busy(btn, false);
  }
});

// Sign in with a session file (kidwatch-cli's session.json) instead of typing the password.
// On the Portal the file is read from a fixed folder filled with adb; on a desktop the user picks it.
const pickImport = !window.KidNative || !!window.KidNative.web;
if (pickImport) $("import-hint").textContent = "Import takes the session.json made by kidwatch-cli login.";
else invoke("import_location").then((p) => { $("import-path").textContent = p; });

async function importSession(text) {
  const btn = $("import-btn");
  busy(btn, true, "Importing…");
  $("login-error").textContent = "";
  try {
    const s = text === null ? await invoke("import_session") : await invoke("import_session_text", { text: text });
    $("login").hidden = true;
    await start(s);
  } catch (e) {
    $("login-error").textContent = (e && e.message) || String(e);
  } finally {
    busy(btn, false);
  }
}
$("import-btn").addEventListener("click", () => {
  if (pickImport) $("import-file").click();
  else importSession(null);
});
$("import-file").addEventListener("change", () => {
  const f = $("import-file").files[0];
  $("import-file").value = "";
  if (!f) return;
  const r = new FileReader();
  r.onload = () => importSession(String(r.result));
  r.onerror = () => { $("login-error").textContent = "The file could not be read."; };
  r.readAsText(f);
});

let logoutArmed = null;
$("logout").addEventListener("click", async (ev) => {
  const btn = ev.currentTarget;
  if (!logoutArmed) {
    btn.textContent = "Tap again";
    logoutArmed = setTimeout(() => { btn.textContent = "Sign out"; logoutArmed = null; }, 4000);
    return;
  }
  clearTimeout(logoutArmed);
  logoutArmed = null;
  btn.textContent = "Sign out";
  await call("logout").catch(() => {});
  showLogin();
});

// ---------------------------------------------------------------- devices
async function loadDevices() {
  devices = await call("devices");
  const box = $("devices");
  clear(box);
  devices.forEach((d) => {
    const b = el("button", "", d.nickname || d.device_id);
    b.dataset.id = d.device_id;
    b.addEventListener("click", () => select(d.device_id));
    box.appendChild(b);
  });
  if (!devices.length) {
    $("device-panel").hidden = true;
    status("No watch is linked to this account yet. Pair it with the phone app first.");
  } else {
    await select(current && devices.some((d) => d.device_id === current) ? current : devices[0].device_id);
  }
}

async function select(id) {
  const changed = current !== id;
  current = id;
  Array.prototype.forEach.call($("devices").children, (b) => b.classList.toggle("active", b.dataset.id === id));
  $("device-panel").hidden = false;
  const d = device(id);
  $("call-actions").hidden = !(native && d && d.video_call_id && ability(d, "a_video_call") === "1" && ability(d, "a_video_call_type") === "360cloud_agora_zx307");
  map.invalidateSize();
  showTarget();
  if (changed) {
    clearTrack();
    lastMsgId = 0;
    unread = 0;
    earlier = [];
    showUnread();
    stopVoice();
    stickerBox(false);
    clear($("messages"));
    contactsOf = null;
    if (!$("tab-contacts").hidden) loadContacts();
  }
  await Promise.all([refreshPosition(), refreshSteps(), pollMessages()]);
}

async function refreshPosition() {
  if (!current) return;
  try {
    const p = await call("last_position", { deviceId: current });
    if (p) {
      showPosition(p);
      status("Updated " + when(Date.now()));
    } else {
      status("No position reported yet.");
    }
  } catch (e) {
    status(e.message, true);
  }
}

async function refreshSteps() {
  if (!current) return;
  try {
    const s = await call("steps", { deviceId: current });
    const goal = Number(s.target_step) || 0;
    const n = Number(s.step) || 0;
    $("steps").textContent = n.toLocaleString() + (goal ? " / " + goal.toLocaleString() : "");
    $("steps-bar").style.width = (goal ? Math.min(100, (n * 100) / goal) : 0) + "%";
  } catch (e) { /* not essential */ }
}

$("btn-locate").addEventListener("click", async (ev) => {
  const btn = ev.currentTarget;
  busy(btn, true, "Locating…");
  status("Asking the watch for its position (up to 1 min)…");
  try {
    const p = await call("locate", { deviceId: current });
    showPosition(p);
    status("Located " + when(Date.now()));
  } catch (e) {
    status(e.message, true);
  } finally {
    busy(btn, false);
  }
});

// Ringing needs a second tap: a touch screen gets touched by accident.
let ringArmed = null;
$("btn-ring").addEventListener("click", async (ev) => {
  const btn = ev.currentTarget;
  const reset = () => { btn.textContent = "Ring watch"; btn.classList.remove("armed"); ringArmed = null; };
  if (!ringArmed) {
    btn.textContent = "Tap again to ring";
    btn.classList.add("armed");
    ringArmed = setTimeout(reset, 4000);
    return;
  }
  clearTimeout(ringArmed);
  reset();
  try {
    await call("ring", { deviceId: current });
    status("The watch rings for 30 seconds.");
  } catch (e) {
    status(e.message, true);
  }
});

// ---------------------------------------------------------------- tabs
Array.prototype.forEach.call(document.querySelectorAll(".tabs button"), (b) =>
  b.addEventListener("click", () => {
    Array.prototype.forEach.call(document.querySelectorAll(".tabs button"), (x) => x.classList.toggle("active", x === b));
    $("tab-history").hidden = b.dataset.tab !== "history";
    $("tab-chat").hidden = b.dataset.tab !== "chat";
    $("tab-contacts").hidden = b.dataset.tab !== "contacts";
    if (b.dataset.tab === "history") { loadHistory(); return; }
    clearTrack();
    refreshPosition();
    if (b.dataset.tab === "contacts") loadContacts();
    else { markRead(); $("messages").scrollTop = $("messages").scrollHeight; }
  })
);

// ---------------------------------------------------------------- history
let histDay = new Date();
function clearTrack() {
  if (track) { track.remove(); track = null; }
  if (dots) { dots.remove(); dots = null; }
}
function isoDay(d) {
  const p = (n) => (n < 10 ? "0" + n : "" + n);
  return d.getFullYear() + "-" + p(d.getMonth() + 1) + "-" + p(d.getDate());
}
async function loadHistory() {
  const today = isoDay(histDay) === isoDay(new Date());
  $("hist-date").textContent = today ? "Today" : histDay.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" });
  $("hist-next").disabled = today;
  $("hist-info").textContent = "Loading…";
  clear($("hist-list"));
  clearTrack();
  try {
    const pts = (await call("history", { deviceId: current, date: isoDay(histDay) }))
      .filter((p) => p.lat && p.lng)
      .sort((a, b) => (a.locate_time || 0) - (b.locate_time || 0));
    if (pts.length) {
      const ll = pts.map((p) => [p.lat, p.lng]);
      track = L.polyline(ll, { color: "#fb923c", weight: 4 }).addTo(map);
      dots = L.layerGroup(ll.map((x) => L.circleMarker(x, { radius: 5, color: "#fb923c", fillOpacity: 1 }))).addTo(map);
      map.fitBounds(track.getBounds(), { padding: [40, 40], maxZoom: 17 });
      pts.slice().reverse().forEach((p) => {
        const li = el("li");
        li.appendChild(el("div", "", when(p.locate_time)));
        li.appendChild(el("div", "muted", p.label || p.addr || p.poi || (p.lat.toFixed(5) + ", " + p.lng.toFixed(5))));
        li.addEventListener("click", () => map.setView([p.lat, p.lng], 17));
        $("hist-list").appendChild(li);
      });
    }
    $("hist-info").textContent = pts.length ? pts.length + " position(s)" : "No position recorded that day.";
  } catch (e) {
    $("hist-info").textContent = e.message;
  }
}
function shiftDay(n) {
  histDay = new Date(histDay.getFullYear(), histDay.getMonth(), histDay.getDate() + n);
  loadHistory();
}
$("hist-prev").addEventListener("click", () => shiftDay(-1));
$("hist-next").addEventListener("click", () => shiftDay(1));

// ---------------------------------------------------------------- chat
function describe(m) {
  const t = m.text || m.content;
  if (t) return t;
  if (m.voice_key) return "Voice message" + (m.voice_length ? " (" + m.voice_length + " s)" : "");
  if (m.image_key) return "Photo";
  return m.notify_content || "[message type " + (m.business_type != null ? m.business_type : "?") + "]";
}

// A message sent to one person only has private_msg 1; the others go to the watch's family group.
function isDirect(m) { return String(m.private_msg) === "1"; }

// Pictures and sounds come through the Rust side, which keeps them on disk (see media.rs).
// Here: one request per file and per run, also when it is asked for twice at the same time.
const mediaUrls = {};
function mediaUrl(kind, key) {
  const id = kind + ":" + key;
  if (!mediaUrls[id]) {
    mediaUrls[id] = call("media", { kind: kind, key: key }).then((f) => {
      if (kind !== "voice") return "data:" + f.mime + ";base64," + f.data;
      const bin = atob(f.data);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      return URL.createObjectURL(new Blob([bytes], { type: f.mime }));
    });
    mediaUrls[id].catch(() => { delete mediaUrls[id]; });
  }
  return mediaUrls[id];
}

// Picture of a message: small one in the list, the full one over the page on a click.
function photoNode(m) {
  const btn = el("button", "photo");
  btn.type = "button";
  btn.title = "Show the photo";
  btn.setAttribute("aria-label", "Photo, show it in full");
  const img = el("img");
  img.alt = "Photo";
  const w = Number(m.small_image_width) || 105, h = Number(m.small_image_height) || 140;
  const scale = Math.min(180 / w, 240 / h);
  img.width = Math.round(w * scale);
  img.height = Math.round(h * scale);
  btn.appendChild(img);
  const small = mediaUrl("image", m.small_image_key || m.image_key);
  small.then((u) => { img.src = u; }, () => {
    btn.textContent = "Photo (could not be loaded)";
    btn.classList.add("failed");
  });
  btn.addEventListener("click", () => showPhoto(m.image_key, small));
  return btn;
}

let viewing = 0;
function showPhoto(key, small) {
  const mine = ++viewing;
  const img = $("viewer-img");
  img.removeAttribute("src");
  $("viewer-info").textContent = "Loading…";
  $("viewer-close").hidden = false;
  $("viewer-actions").hidden = true;
  $("viewer").hidden = false;
  $("viewer-close").focus();
  small.then((u) => { if (mine === viewing && !img.getAttribute("src")) img.src = u; }, () => {});
  mediaUrl("image", key).then((u) => {
    if (mine !== viewing) return;
    img.src = u;
    $("viewer-info").textContent = "";
  }, (e) => {
    if (mine === viewing) $("viewer-info").textContent = "The photo could not be loaded: " + e.message;
  });
}
function closePhoto() {
  viewing++;
  photoData = null;
  $("viewer").hidden = true;
}
$("viewer").addEventListener("click", closePhoto);
document.addEventListener("keydown", (ev) => {
  if (ev.key === "Escape" && !$("viewer").hidden) closePhoto();
});

// Voice message: a button that plays it, and stops it on a second click. One plays at a time.
const ICON_PLAY = "M8 5.500v13a1 1 0 0 0 1.500.900l10.500-6.500a1 1 0 0 0 0-1.700L9.500 4.600A1 1 0 0 0 8 5.500z";
const ICON_STOP = "M7 6h10a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1z";
function icon(path) {
  const ns = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(ns, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", "ico");
  const p = document.createElementNS(ns, "path");
  p.setAttribute("fill", "currentColor");
  p.setAttribute("d", path);
  svg.appendChild(p);
  return svg;
}

let playing = null; // { audio, reset }
function stopVoice() {
  if (!playing) return;
  const p = playing;
  playing = null;
  if (p.audio) p.audio.pause();
  p.reset();
}

function voiceNode(m) {
  const box = el("div", "voice");
  const btn = el("button", "play");
  btn.type = "button";
  const label = el("span", "", describe(m));
  const set = (on) => {
    clear(btn);
    btn.appendChild(icon(on ? ICON_STOP : ICON_PLAY));
    btn.classList.toggle("on", on);
    btn.title = on ? "Stop" : "Play the voice message";
    btn.setAttribute("aria-label", btn.title);
  };
  set(false);
  btn.addEventListener("click", async () => {
    if (playing && playing.btn === btn) return stopVoice();
    stopVoice();
    const me = { btn: btn, audio: null, reset: () => set(false) };
    playing = me;
    set(true);
    try {
      const url = await mediaUrl("voice", m.voice_key);
      if (playing !== me) return;
      me.audio = new Audio(url);
      const spk = window.KidNative && window.KidNative.source ? window.KidNative.source("spk") : "";
      if (spk && me.audio.setSinkId) await me.audio.setSinkId(spk).catch(() => {}); // gone: the default speaker
      if (playing !== me) return;
      me.audio.addEventListener("ended", () => { if (playing === me) stopVoice(); });
      await me.audio.play();
    } catch (e) {
      if (playing === me) stopVoice();
      status("The voice message could not be played: " + (e.message || e), true);
    }
  });
  box.appendChild(btn);
  box.appendChild(label);
  return box;
}

function stickerNode(m) {
  const box = el("div", "", "");
  const img = el("img", "sticker");
  img.alt = m.bitmap_name || "Sticker";
  img.width = 96;
  img.height = 96;
  box.appendChild(img);
  mediaUrl("sticker", m.bitmap_url).then((u) => { img.src = u; }, () => { box.textContent = "Sticker"; });
  return box;
}

function bodyNode(m) {
  if (m.text || m.content) return el("div", "", describe(m));
  if (m.voice_key) return voiceNode(m);
  if (m.image_key) return photoNode(m);
  if (m.bitmap_url) return stickerNode(m);
  return el("div", "", describe(m));
}

// Which messages the list shows: all, those of the group, or the direct ones.
Array.prototype.forEach.call(document.querySelectorAll("#chat-filter button"), (b) => {
  b.addEventListener("click", () => {
    Array.prototype.forEach.call(document.querySelectorAll("#chat-filter button"), (x) => {
      x.classList.toggle("active", x === b);
      x.setAttribute("aria-pressed", x === b ? "true" : "false");
    });
    const ul = $("messages");
    ul.className = b.dataset.show === "all" ? "" : "only-" + b.dataset.show;
    ul.scrollTop = ul.scrollHeight;
  });
});

// Unread messages: those of the others that came since the user last touched the chat.
// The last one seen is remembered for each watch, also across restarts.
let unread = 0;
function seenKey() { return "kw-seen-" + current; }
function seenId() {
  try { return Number(localStorage.getItem(seenKey())) || 0; } catch (e) { return 0; }
}
function showUnread() {
  $("chat-badge").textContent = unread;
  $("chat-badge").hidden = !unread;
  if (native && native.badge) native.badge(unread);
}
function markRead() {
  if (!current) return;
  if (lastMsgId > seenId()) {
    try { localStorage.setItem(seenKey(), String(lastMsgId)); } catch (e) { /* not kept, then */ }
  }
  if (!unread) return;
  unread = 0;
  Array.prototype.forEach.call(document.querySelectorAll("#messages li.unread"), (li) => li.classList.remove("unread"));
  showUnread();
}
function chatShown() { return !$("tab-chat").hidden && !$("device-panel").hidden && !document.hidden; }
// Touching the app with the chat on screen counts as reading it. A window on a PC also has to be
// the one in use; on the Portal the app is always in front, so only a touch tells.
function reading() { return chatShown() && !!native && !!native.web && document.hasFocus(); }
["pointerdown", "keydown"].forEach((t) => document.addEventListener(t, () => { if (chatShown()) markRead(); }, true));
window.addEventListener("focus", () => { if (chatShown()) markRead(); });

// The list starts with the newest messages; the older ones of the history come on request.
const SHOW = 200;
let earlier = [];

function msgNode(m, seen) {
  const mine = m.sender_id === myQid;
  const direct = isDirect(m);
  const li = el("li", (mine ? "mine " : "") + (direct ? "direct" : "group"));
  if (!mine && m.msg_id && m.msg_id > seen) li.classList.add("unread");
  const who = el("div", "who");
  who.appendChild(el("span", "kind", direct ? "Direct" : "Group"));
  who.appendChild(document.createTextNode((mine ? "" : (m.sender_name || "") + " · ") + when(m.push_time)));
  li.appendChild(who);
  li.appendChild(bodyNode(m));
  return li;
}

function earlierNode() {
  const li = el("li", "earlier");
  const b = el("button", "", "Show earlier messages (" + earlier.length + ")");
  b.type = "button";
  b.addEventListener("click", () => {
    const ul = $("messages");
    const before = ul.scrollHeight;
    const part = earlier.splice(Math.max(0, earlier.length - SHOW), SHOW);
    const frag = document.createDocumentFragment();
    if (earlier.length) frag.appendChild(earlierNode());
    part.forEach((m) => frag.appendChild(msgNode(m, Infinity)));
    ul.replaceChild(frag, li);
    ul.scrollTop += ul.scrollHeight - before;
  });
  li.appendChild(b);
  return li;
}

let polling = false;
async function pollMessages() {
  if (!current || polling) return;
  polling = true;
  const device = current;
  const first = lastMsgId === 0;
  try {
    let msgs = (await call("messages", { after: lastMsgId })).sort((a, b) => (a.msg_id || 0) - (b.msg_id || 0));
    if (device !== current) return;
    const ul = $("messages");
    msgs.forEach((m) => { if (m.msg_id) lastMsgId = Math.max(lastMsgId, m.msg_id); });
    // Keep what belongs to this watch: sent by it, sent to it, or in its family group.
    if (devices.length > 1) msgs = msgs.filter((m) => [m.sender_id, m.receiver_id, m.group_id].indexOf(device) >= 0);
    // The first time on this machine nothing counts as unread.
    let seen = seenId();
    if (first && !seen) { markRead(); seen = lastMsgId; }
    if (first && msgs.length > SHOW) {
      earlier = msgs.slice(0, msgs.length - SHOW);
      msgs = msgs.slice(msgs.length - SHOW);
      ul.appendChild(earlierNode());
    }
    let fresh = 0;
    msgs.forEach((m) => {
      const li = msgNode(m, seen);
      if (li.classList.contains("unread")) fresh++;
      ul.appendChild(li);
    });
    if (msgs.length) ul.scrollTop = ul.scrollHeight;
    if (fresh) {
      unread += fresh;
      showUnread();
      // A sound for what comes while the app runs, not for what was waiting at the start.
      if (!first && native && native.chime) native.chime();
      // What was waiting at the start stays marked until the chat is touched.
      if (!first && reading()) markRead();
    }
  } catch (e) {
    status(e.message, true);
  } finally {
    polling = false;
  }
}

// ---------------------------------------------------------------- contacts
// The people in the watch's contact list, with their phone numbers.
let contactsOf = null;
async function loadContacts() {
  const id = current;
  if (!id || contactsOf === id) return;
  const ul = $("contact-list");
  clear(ul);
  $("contact-info").textContent = "Loading…";
  try {
    const list = await call("contacts", { deviceId: id });
    if (id !== current) return;
    contactsOf = id;
    $("contact-info").textContent = list.length ? "" : "This watch has no contacts.";
    list.forEach((c) => {
      const li = el("li");
      li.appendChild(el("span", "name", c.cor_name || "(no name)"));
      li.appendChild(el("span", "phone", [c.country_code, c.phone_number].filter(Boolean).join(" ") || "no number"));
      ul.appendChild(li);
    });
  } catch (e) {
    $("contact-info").textContent = e.message;
  }
}

// ---------------------------------------------------------------- sending
// To the family group of the watch (everybody in it gets the message) or to the watch alone.
let sendDirect = false;
try { sendDirect = localStorage.getItem("kw-to") === "direct"; } catch (e) { /* default */ }
function showTarget() {
  const d = device(current);
  const name = (d && d.nickname) || "Watch";
  Array.prototype.forEach.call($("chat-target").children, (b) => {
    const on = (b.dataset.to === "direct") === sendDirect;
    b.classList.toggle("active", on);
    b.setAttribute("aria-pressed", on ? "true" : "false");
    if (b.dataset.to === "direct") b.textContent = "To " + name;
  });
  $("chat-text").placeholder = "Message to " + targetName();
}
Array.prototype.forEach.call($("chat-target").children, (b) => b.addEventListener("click", () => {
  sendDirect = b.dataset.to === "direct";
  try { localStorage.setItem("kw-to", sendDirect ? "direct" : "group"); } catch (e) { /* not kept */ }
  showTarget();
}));
function targetName() {
  const d = device(current);
  return sendDirect ? ((d && d.nickname) || "the watch") + " only" : "the family group";
}

async function send(cmd, args, done) {
  const to = { deviceId: current, direct: sendDirect };
  Object.keys(args).forEach((k) => { to[k] = args[k]; });
  try {
    await call(cmd, to);
    status(done || "");
    await pollMessages();
    markRead();
    return true;
  } catch (e) {
    status(e.message, true);
    return false;
  }
}

$("chat-form").addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const text = $("chat-text").value.trim();
  if (!text || !current) return;
  if (await send("send_text", { text: text })) $("chat-text").value = "";
});

// Stickers: the set this kind of watch shows (ids 1001 to 1024, pictures in ui/stickers).
const STICKERS = ["Smile", "Clever", "Blow a kiss", "Facepalm", "Laughing crying", "Crying", "Like", "Cool", "Grimace", "Dazed",
  "Sleepy", "Applause", "Angry", "Thumbs up", "Smug", "Cold sweat", "Ice cream", "Shocked", "Sick", "Gift", "Sneer", "Shy",
  "Disappointed", "Flower"];
function stickerBox(open) {
  const box = $("sticker-box");
  box.hidden = !open;
  $("sticker-btn").classList.toggle("on", open);
  if (!open || box.firstChild) return;
  STICKERS.forEach((name, i) => {
    const id = 1001 + i;
    const b = el("button");
    b.type = "button";
    b.title = name;
    b.setAttribute("aria-label", "Send the sticker " + name);
    const img = el("img");
    img.src = "stickers/" + id + ".png";
    img.alt = "";
    b.appendChild(img);
    b.addEventListener("click", () => {
      stickerBox(false);
      if (current) send("send_sticker", { id: id });
    });
    box.appendChild(b);
  });
}
$("sticker-btn").addEventListener("click", () => stickerBox($("sticker-box").hidden));

// Photos: picked from the machine, made small like the phone app's (1152 pixels at most), shown
// once more before they leave.
const PHOTO_MAX = 1152;
let photoData = null;
// The Portal has nothing to pick a file with ("This intent is not supported"): no button there.
if (window.KidNative && !window.KidNative.web) $("photo-btn").hidden = true;
$("photo-btn").addEventListener("click", () => {
  if (!current) return;
  $("photo-file").value = "";
  $("photo-file").click();
});
$("photo-file").addEventListener("change", () => {
  const file = $("photo-file").files[0];
  if (!file) return;
  const reader = new FileReader();
  reader.onerror = () => status("The photo could not be read.", true);
  reader.onload = () => {
    const img = new Image();
    img.onerror = () => status("This file is not a picture the app can read.", true);
    img.onload = () => {
      const k = Math.min(1, PHOTO_MAX / Math.max(img.naturalWidth, img.naturalHeight));
      const c = document.createElement("canvas");
      c.width = Math.max(1, Math.round(img.naturalWidth * k));
      c.height = Math.max(1, Math.round(img.naturalHeight * k));
      const g = c.getContext("2d");
      g.fillStyle = "#fff"; // behind a see-through picture
      g.fillRect(0, 0, c.width, c.height);
      g.drawImage(img, 0, 0, c.width, c.height);
      confirmPhoto(c.toDataURL("image/jpeg", 0.85));
    };
    img.src = reader.result;
  };
  reader.readAsDataURL(file);
});
function confirmPhoto(url) {
  viewing++;
  photoData = url;
  $("viewer-img").src = url;
  $("viewer-info").textContent = "Send this photo to " + targetName() + "?";
  $("viewer-close").hidden = true;
  $("viewer-actions").hidden = false;
  $("viewer").hidden = false;
  $("viewer-send").focus();
}
$("viewer-send").addEventListener("click", async (ev) => {
  ev.stopPropagation();
  const data = photoData;
  closePhoto();
  if (!data || !current) return;
  status("Sending the photo…");
  await send("send_image", { data: data.slice(data.indexOf(",") + 1) }, "Photo sent.");
});

// Voice messages (15 s at most, the watch only plays AMR). The Portal records in its Android code,
// which hands a file; elsewhere the page records from the microphone and the core makes the file.
const VOICE_MAX_S = 15;
let voiceTimer = null, voiceStarted = 0;

const nativeRecorder = {
  start: async () => window.KidNative.voiceStart(),
  stop: async (keep) => {
    const path = window.KidNative.voiceStop(keep);
    return path ? { cmd: "send_voice", args: { path: path } } : null;
  },
};

const webRecorder = (() => {
  let stream = null, ctx = null, node = null, chunks = [];
  function release() {
    if (node) { node.onaudioprocess = null; node.disconnect(); }
    if (stream) stream.getTracks().forEach((t) => t.stop());
    const c = ctx;
    stream = ctx = node = null;
    return c;
  }
  return {
    start: async () => {
      try {
        const want = { echoCancellation: true, noiseSuppression: true };
        const micId = window.KidNative && window.KidNative.source ? window.KidNative.source("mic") : "";
        if (micId) want.deviceId = micId; // a wish: the default microphone when that one is unplugged
        stream = await navigator.mediaDevices.getUserMedia({ audio: want });
      } catch (e) {
        return e && (e.name === "NotAllowedError" || e.name === "SecurityError") ? "permission" : "error";
      }
      try {
        ctx = new (window.AudioContext || window.webkitAudioContext)();
        await ctx.resume();
        chunks = [];
        const src = ctx.createMediaStreamSource(stream);
        node = ctx.createScriptProcessor(4096, 1, 1);
        node.onaudioprocess = (ev) => chunks.push(new Float32Array(ev.inputBuffer.getChannelData(0)));
        src.connect(node);
        node.connect(ctx.destination); // it plays nothing, but only runs when connected
        return "";
      } catch (e) {
        const c = release();
        if (c) c.close();
        return "error";
      }
    },
    stop: async (keep) => {
      const rate = ctx ? ctx.sampleRate : 0;
      const c = release();
      if (c) c.close();
      const got = chunks;
      chunks = [];
      const n = got.reduce((a, b) => a + b.length, 0);
      if (!keep || !n || !rate) return null;
      // To 8 kHz mono, 16 bit: what the AMR encoder takes.
      const Offline = window.OfflineAudioContext || window.webkitOfflineAudioContext;
      const off = new Offline(1, Math.max(1, Math.round(n * 8000 / rate)), 8000);
      const buf = off.createBuffer(1, n, rate);
      const all = buf.getChannelData(0);
      let at = 0;
      got.forEach((b) => { all.set(b, at); at += b.length; });
      const play = off.createBufferSource();
      play.buffer = buf;
      play.connect(off.destination);
      play.start();
      const out = (await off.startRendering()).getChannelData(0);
      const bytes = new Uint8Array(out.length * 2);
      const view = new DataView(bytes.buffer);
      for (let i = 0; i < out.length; i++) view.setInt16(i * 2, Math.max(-1, Math.min(1, out[i])) * 32767, true);
      let bin = "";
      for (let i = 0; i < bytes.length; i += 8192) bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 8192));
      return { cmd: "send_voice_pcm", args: { pcm: btoa(bin) } };
    },
  };
})();

const recorder = window.KidNative && window.KidNative.voiceStart ? nativeRecorder
  : navigator.mediaDevices && navigator.mediaDevices.getUserMedia ? webRecorder : null;

function voiceUi(recording) {
  $("voice-bar").hidden = !recording;
  $("chat-tools").hidden = recording;
  if (recording) stickerBox(false);
}

function voiceEnd(keep) {
  clearInterval(voiceTimer);
  voiceTimer = null;
  voiceUi(false);
  return recorder.stop(keep);
}

async function voiceSend() {
  if (!voiceTimer) return;
  const tooShort = Date.now() - voiceStarted < 1000;
  const rec = await voiceEnd(!tooShort && !!current).catch(() => null);
  if (tooShort) return status("Recording too short.", true);
  if (!rec || !current) return status("Nothing was recorded.", true);
  status("Sending the voice message…");
  await send(rec.cmd, rec.args, "Voice message sent.");
}

if (recorder) {
  let starting = false;
  $("voice-btn").hidden = false;
  $("voice-btn").addEventListener("click", async () => {
    if (!current || voiceTimer || starting) return;
    if (active) return status("Not during a call.", true);
    starting = true;
    const why = await recorder.start().catch(() => "error");
    starting = false;
    if (why) {
      const msgs = { permission: "Allow the microphone, then try again.", busy: "The microphone is in use." };
      return status(msgs[why] || "Could not start recording.", true);
    }
    status("");
    stopVoice();
    voiceStarted = Date.now();
    voiceUi(true);
    const tick = () => {
      const s = Math.floor((Date.now() - voiceStarted) / 1000);
      $("voice-time").textContent = "Recording… " + s + " / " + VOICE_MAX_S + " s";
      if (s >= VOICE_MAX_S) voiceSend();
    };
    tick();
    voiceTimer = setInterval(tick, 250);
  });
  $("voice-send").addEventListener("click", voiceSend);
  $("voice-cancel").addEventListener("click", () => {
    if (voiceTimer) voiceEnd(false).catch(() => {});
  });
}

// ---------------------------------------------------------------- calls
// Signalling and call state are in the Rust core ("call" events and call_* commands); sound and
// picture are in the Android code (window.KidNative, and window.onKidCall for what it reports).
const native = window.KidNative || null;
const NO_ANSWER_MS = 45000;      // like the phone app
const RING_MAX_MS = 50000;       // the watch gives up after 45 s, also when it cannot tell us
let active = null;               // { state: "outgoing" | "incoming" | "active", deviceId, video, camera, mic, since }
let callTimer = null, callClock = null;

function device(id) { return devices.filter((d) => d.device_id === id)[0]; }
function ability(d, key) {
  const a = d.cloud_conf && d.cloud_conf.ability;
  return a && a[key] != null ? String(a[key]) : "";
}
function setting(d, key) {
  const a = d.cloud_conf && d.cloud_conf.state;
  return a && a[key] != null ? String(a[key]) : "";
}
/** Picture size the watch expects. */
function pictureSize(d) {
  const m = d && ability(d, "a_video_set_resolution") === "1" && /^(\d+),(\d+)$/.exec(setting(d, "s_video_resolution"));
  return m ? { width: Number(m[1]), height: Number(m[2]) } : { width: 240, height: 240 };
}
function endText(reason) {
  if (reason === 1502) return "The watch declined the call.";
  if (reason === 1505) return "The watch is busy.";
  if (reason === 1508) return "No answer.";
  if (reason === 1503) return "Missed call.";
  if (reason === 1507 || reason === 1509) return "The watch ended the call: it is too hot.";
  return "Call ended.";
}

function drawCall() {
  $("call").hidden = !active;
  if (!active) return;
  const d = device(active.deviceId);
  const name = (d && d.nickname) || "Watch";
  let text = "";
  if (active.state === "outgoing") text = "Calling…";
  else if (active.state === "incoming") text = active.video ? "Incoming video call" : "Incoming voice call";
  else {
    const s = Math.floor((Date.now() - active.since) / 1000);
    text = Math.floor(s / 60) + ":" + (s % 60 < 10 ? "0" : "") + (s % 60);
  }
  $("call-name").textContent = $("call-strip-name").textContent = name;
  $("call-status").textContent = $("call-strip-status").textContent = text;
  const live = active.state !== "incoming";
  $("call-answer").hidden = live;
  $("call-hangup").textContent = live ? "Hang up" : "Decline";
  $("call-mic").hidden = !live;
  $("call-mic").textContent = active.mic ? "Mute" : "Unmute";
  $("call-mic").classList.toggle("on", !active.mic);
  $("call-cam").hidden = !live || !active.video;
  $("call-cam").textContent = active.camera ? "Camera off" : "Camera on";
  $("call-cam").classList.toggle("on", !active.camera);
}

function openCall(c) {
  active = c;
  if (voiceTimer) voiceEnd(false).catch(() => {}); // the call needs the microphone
  stopVoice();
  if (native) native.setInCall(true);
  clearTimeout(callTimer);
  clearInterval(callClock);
  callClock = setInterval(drawCall, 1000);
  drawCall();
}

/** Close the call screen and stop sound and picture. Does not tell the watch. */
function closeCall(message) {
  if (!active) return;
  callLog("close:", message || "Call ended.", "state", active.state);
  active = null;
  clearTimeout(callTimer);
  clearInterval(callClock);
  if (native) {
    native.ring(false);
    native.leave();
    native.setInCall(false);
  }
  drawCall();
  status(message || "Call ended.");
}

/** End the call from our side: tell the watch, then close. */
async function hangUp(reason, message) {
  if (!active) return;
  callLog("hang up:", reason);
  closeCall(message);
  await call("call_end", { reason: reason }).catch(() => {});
}

/** A line for the call log, where there is one (the Windows program). */
function callLog() {
  if (native && native.log) native.log.apply(null, ["app"].concat(Array.prototype.slice.call(arguments)));
}

function connected() {
  if (!active || active.state === "active") return;
  callLog("connected");
  clearTimeout(callTimer);
  active.state = "active";
  active.since = Date.now();
  drawCall();
}

/** Hand the channel to the Android side. */
function join(info) {
  const size = pictureSize(device(active.deviceId));
  info.width = size.width;
  info.height = size.height;
  info.camera = active.camera;
  native.join(JSON.stringify(info));
}

async function startCall(wantVideo) {
  const d = device(current);
  if (!native || !d || active) return;
  // A watch without voice calls gets a video call in which we do not send our picture.
  const voice = !wantVideo && ability(d, "a_voice_call") === "1";
  if (!native.canCall(wantVideo)) {
    status("Allow the microphone" + (wantVideo ? " and the camera" : "") + ", then call again.", true);
    return;
  }
  openCall({ state: "outgoing", deviceId: d.device_id, video: !voice, camera: wantVideo, mic: true });
  try {
    const info = await call("call_start", { deviceId: d.device_id, peerCallId: String(d.video_call_id), talkType: voice ? 0 : 1 });
    if (!active) { call("call_end", { reason: 1503 }).catch(() => {}); return; }
    join(info);
    callTimer = setTimeout(() => hangUp(1508, "No answer."), NO_ANSWER_MS);
  } catch (e) {
    closeCall(e.message);
    status(e.message, true);
  }
}

function incomingCall(c) {
  if (active) return;
  openCall({ state: "incoming", deviceId: c.device_id, video: c.talk_type !== 0, camera: c.talk_type !== 0, mic: true });
  if (native) native.ring(true);
  callTimer = setTimeout(() => hangUp(1502, "Missed call."), RING_MAX_MS);
}

$("btn-video").addEventListener("click", () => startCall(true));
$("btn-voice").addEventListener("click", () => startCall(false));

$("call-answer").addEventListener("click", async () => {
  if (!active || active.state !== "incoming" || !native) return;
  if (!native.canCall(active.video)) {
    $("call-status").textContent = "Allow the microphone" + (active.video ? " and the camera" : "") + ", then answer.";
    return;
  }
  clearTimeout(callTimer);
  native.ring(false);
  try {
    const info = await call("call_answer");
    if (!active) return;
    connected();
    join(info);
  } catch (e) {
    closeCall(e.message);
    status(e.message, true);
  }
});

$("call-hangup").addEventListener("click", () => {
  if (!active) return;
  callLog("Hang up pressed");
  if (active.state === "incoming") hangUp(1502, "Call declined.");
  else hangUp(active.state === "outgoing" ? 1503 : 1501, "Call ended.");
});

$("call-mic").addEventListener("click", () => {
  if (!active) return;
  active.mic = !active.mic;
  native.setMicrophone(active.mic);
  drawCall();
});

$("call-cam").addEventListener("click", () => {
  if (!active) return;
  if (!active.camera && !native.canCall(true)) return;
  active.camera = !active.camera;
  native.setCamera(active.camera);
  drawCall();
});

/** From the Rust core. */
function onCallEvent(ev) {
  callLog("from the core:", ev.type, ev.reason != null ? ev.reason : "");
  if (ev.type === "incoming") incomingCall(ev.call);
  else if (ev.type === "answered") connected();
  else if (ev.type === "ended") closeCall(endText(active && active.state === "incoming" ? 1503 : ev.reason));
}

/** From the Android side. */
window.onKidCall = (ev) => {
  if (!active) return;
  callLog("from the call:", ev.type, ev.code || "");
  if (ev.type === "joined") call("call_joined").catch(() => {});
  else if (ev.type === "peer-joined") connected();          // the watch is in: as good as its answer
  else if (ev.type === "peer-left") hangUp(1501, "Call ended.");
  else if (ev.type === "lost") hangUp(1506, "The connection was lost.");
  else if (ev.type === "error") hangUp(1506, "The call could not be set up (error " + ev.code + ").");
};

async function startCalls() {
  await window.__TAURI__.event.listen("call", (e) => onCallEvent(e.payload));
  if (native) native.attach(await invoke("native_port"));
  const pending = await invoke("call_pending");
  if (pending) incomingCall(pending);
}

// ---------------------------------------------------------------- start
async function start(s) {
  myQid = s.qid;
  await loadDevices().catch((e) => status(e.message, true));
  timers.forEach(clearInterval);
  timers = [
    setInterval(() => { if ($("tab-history").hidden) refreshPosition(); }, REFRESH_MS),
    setInterval(refreshSteps, 5 * REFRESH_MS),
    setInterval(pollMessages, 20000),
  ];
}

(async () => {
  startCalls().catch((e) => status(String(e && e.message || e), true));
  const s = await invoke("status");
  if (s.logged_in) await start(s);
  else showLogin();
})();
