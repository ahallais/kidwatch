# KidWatch

An app for the **360 / Botslab E3 Pro** kids' smartwatch (Rust + Tauri 2), for the **Portal+** (Android 9) and for
Windows or Linux desktops. It uses the same cloud API as the
official Android app "Safety Watch" (`com.qihoo.kids.watch.intl`), reconstructed by decompiling version 3.3.4.

> Unofficial and not affiliated with Qihoo 360 or Botslab. See `re/NOTES.md` for what was checked against the real
> servers and what is still a guess.

| Windows | Portal+ |
|---|---|
| ![KidWatch on a PC](docs/pc.png) | ![KidWatch on a Portal+](docs/portal.jpg) |

## What it does
* Sign in with the parent account (phone number + password, as in the phone app)
* Map with the last position, accuracy circle, address, battery and steps today. Refreshes every minute.
* **Locate now**: asks the watch for a fresh fix and waits for it
* **Ring watch**: rings for 30 s (find the watch)
* Track history for a given day
* **Contacts**: the people in the watch's contact list, with their phone numbers.
* **Chat**: texts, photos, stickers and voice messages, received and sent, to the watch's family group or to the
  watch alone. A new message makes a sound and shows an unread count. The history is kept on the machine; photos and
  voice messages are kept for 60 days. Sending photos is on Windows only.
* **Video and voice calls** with the watch, in both directions on the Portal. A call from the watch rings and
  brings the app to the front. On Windows only calls to the watch are possible, not calls from it: see
  [the limitations of the PC version](kidwatch-windows/README.md#what-works-and-what-does-not).

Not possible without the phone app: pairing a new watch, real-time push (we poll instead: positions every minute,
messages every 20 seconds, calls every 3 seconds).

## Install
Both programs are on the [Releases](../../releases) page. The watch must already be paired with the official phone app.

### Windows 10 / 11
1. Download `KidWatch-windows.zip` and unzip it anywhere. Keep `WebView2Loader.dll` beside `KidWatch.exe`.
2. Start `KidWatch.exe`. It is not signed, so Windows may show "Windows protected your PC": choose
   **More info**, then **Run anyway**. If the window stays empty, install "WebView2 Runtime" from Microsoft.
3. Sign in (see below). Windows asks for the microphone and camera the first time a call or a voice message needs them.

### Portal+ (Android 9)
The Portal has no app store, so the app is installed from a computer with `adb` (Android platform tools).
1. On the Portal: **Settings > Debug > ADB Enabled**. Connect it to the computer over USB-C, or over the network
   with `adb connect <address of the Portal>:5555`.
2. Download `KidWatch.apk` and run `adb install -r KidWatch.apk`.
3. Start KidWatch from the Portal's apps and sign in (see below). Allow the microphone and camera when asked.

An update installs the same way, over the old one. The app starts again after a reboot and stays in memory so that
calls from the watch can ring; it returns to the Portal home screen after 20 minutes without a touch.

### Sign in
Type the country code, phone number and password of the parent account. **A new sign-in ends the session of the
other places where this account is signed in with KidWatch**, so with two machines sign in on one and hand its session to the
other:
* the session is a file `session.json` (`%APPDATA%\fr.hallais.kidwatch\` on Windows, `~/.config/kidwatch/` for the
  command-line tool). It holds the login token: keep it private.
* Windows: **Import session file** on the sign-in screen, and pick that file.
* Portal+: `adb push session.json /sdcard/Android/data/fr.hallais.kidwatch/files/session.json`, then
  **Import session file** on the sign-in screen (`kidwatch-portal/install-portal.sh` does the install and this copy).

## Layout
```
kidwatch-api/      API client library: request encryption, endpoints, models (+ tests against a Java reference)
kidwatch-cli/      command-line tool, a project of its own: sign in, keep the session, send messages (see its README)
kidwatch-portal/   Tauri app for the Portal+ and desktops (src-tauri = Rust side and the Android project, ui = HTML/JS)
kidwatch-windows/  the same app as a Windows program: a thin shell around kidwatch-portal (see its README)
re/                reverse-engineering notes, OpenAPI spec (re/openapi.yaml, viewer: re/swagger/index.html), helper scripts
```
The root `Cargo.toml` is a workspace of `kidwatch-api`, `kidwatch-portal/src-tauri` and `kidwatch-windows/src-tauri`. `kidwatch-cli` is outside it and
builds on its own. (`re/apk`, `re/xapk`, `re/src` hold the APK and the decompiled code. They are git-ignored.)

## Command line
```sh
cd kidwatch-cli && cargo build --release      # -> kidwatch-cli/target/release/kidwatch-cli
kidwatch-cli login +84 912345678              # asks for the password
kidwatch-cli send "Time to come home"
kidwatch-cli send-voice --convert hello.mp3   # or: send-voice hello.amr
```
The session is saved in `~/.config/kidwatch/session.json` (contains the token). More in `kidwatch-cli/README.md`.

## Building for the Portal+
Needs Rust with the Android targets, Node, JDK 17, and the Android SDK and NDK (paths in `kidwatch-portal/env.sh`).
```sh
cd kidwatch-portal
./build-android.sh      # -> kidwatch-portal/KidWatch.apk (arm64 + 32-bit ARM)
./install-portal.sh     # adb install, copies the CLI session to the Portal, starts the app
```

* The APK is signed with `kidwatch-portal/keystore/kidwatch.jks`; its password is in `kidwatch-portal/src-tauri/gen/android/keystore.properties`.
  Neither is under version control. Keep both: an update installs over the app only if signed with the same key.
* The app keeps its session in its private data folder. While it is not signed in, it takes a session from
  `/sdcard/Android/data/fr.hallais.kidwatch/files/session.json` if there is one (that is what `install-portal.sh` copies).
  **Import session file** on the sign-in screen reads the same file at any time.
  Otherwise sign in on the Portal with country code, phone number and password.
* Calls use the Agora SDK, like the phone app, and need the microphone and camera permissions. The watch here has no
  voice-only calls, so "Voice call" is a video call in which the Portal does not send its picture.
* The app starts after a reboot and stays in memory (a permanent notification) so that calls from the watch can ring.
* It returns to the Portal home screen after 20 minutes without a touch (`IDLE_HOME_MS` in `MainActivity.kt`).

## Building for Windows
`kidwatch-windows/` is the same app as a Windows program (calls through Agora's native Windows library). It builds
on Windows only; see its README.
```powershell
cd kidwatch-windows; .\build-windows.ps1 -AgoraSdk <the sdk folder of Agora's Video SDK for Windows>   # -> KidWatch-windows.zip
```
The "Windows build" workflow (`.github/workflows/windows.yml`, started by hand) builds the same zip on GitHub
(changed on 2026-12-26 and not run since).

Dev run of the Portal app on a Linux desktop: `cd kidwatch-portal && npm install && npx tauri dev`.

## Re-deriving things from a newer APK
```sh
JAVA_HOME=~/.local/opt/jdk ~/.local/opt/jadx/bin/jadx -d re/src re/xapk/com.qihoo.kids.watch.intl.apk
re/tools/gen_openapi.sh                                                     # endpoints -> openapi.yaml/json + swagger page
python3 -I re/tools/beans.py re/src/sources TrackBean DeviceBean           # JSON field names
re/tools/gen_vectors.sh                                                     # crypto test vectors
```
