# kidwatch-windows

The Windows version of KidWatch. It is the Portal app in a desktop window: the Rust side comes from
`kidwatch-portal/src-tauri` (used as a library) and the pages from `kidwatch-portal/ui`. This folder only holds the
Windows shell: window settings (`src-tauri/tauri.conf.json`), the program entry (`src-tauri/src/main.rs`) and the build.
A change to the Portal app's pages or commands therefore reaches both versions.

## What works and what does not
Works on the PC:
* sign in, and see the watch's location on the map, with the battery level and the number of steps
* Locate now, Ring watch and the track history of a day
* receive messages, and send them: texts, stickers, photos and voice messages, to the watch's family group or to
  the watch alone (each message is marked Group or Direct). A new message makes a sound, shows a count on the Chat
  tab and in the window title, and makes the taskbar button flash.
* call the watch: the watch rings and can answer

Limitations of the PC version:
* **Calls from the watch are not received.** Only the PC can start a call. Use the Portal to be called by the watch.
* In a call started from the PC, the PC shows and hears the watch, but **the watch does not show the PC's
  picture** (see "Known problem" below).

## How it is made
Calls and voice messages use the camera and microphone of the PC (`kidwatch-portal/ui/webcall.js` for calls, through
the Agora web library; on the Portal the Android code does that job). Windows asks for the camera and microphone the
first time.
With several cameras, microphones or speakers, the sliders button (beside Sign out, and on the call screen) opens
**Camera and sound** to choose which ones to use; the choice is kept, and can be changed during a call.
What the Portal lacks compared with this: sending photos (it has nothing to pick a file with).

## Build
On Linux, with Docker:
```sh
./build-windows.sh      # -> KidWatch-windows.zip (KidWatch.exe + WebView2Loader.dll)
```
On Windows, with Rust and Node:
```sh
npm install
npx tauri build         # -> an installer in ..\target\release\bundle\nsis
```

## Use
Unzip, keep `WebView2Loader.dll` beside `KidWatch.exe`, and start `KidWatch.exe`. Windows 10 and 11 normally have the
WebView2 runtime it needs; if the window stays empty, install "WebView2 Runtime" from Microsoft.

Sign in with **Import session file** and choose the `session.json` that `kidwatch-cli login` made
(`~/.config/kidwatch/session.json`). Typing the phone number and password also works, but a new sign-in ends the
session of the Portal and of the command line, which would then need the new session file.

The session is kept in `%APPDATA%\fr.hallais.kidwatch\session.json`.
Known problem (2026-12-26): in a video call from Windows the PC gets the watch's picture and sound, and sends its
own (H.264 240x240 and G.722, without loss), but the watch shows its waiting picture instead of the PC's camera.
The cause is not found yet. To test another format, **Camera and sound > Picture sent** can be set to VP8.
Calls work fully on the Portal.
Each call writes what happened (devices, codecs, what was sent and received, errors) to
`%APPDATA%\fr.hallais.kidwatch\call.log`: the file to look at when a call has no picture or no sound.
The chat history is kept without limit in `%APPDATA%\fr.hallais.kidwatch\chat-<account>.jsonl` (the server only
keeps messages for a short time).
Photos and voice messages of the chat are kept for 60 days in `%LOCALAPPDATA%\fr.hallais.kidwatch\media`, so they
are downloaded once.
