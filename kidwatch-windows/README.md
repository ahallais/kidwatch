# kidwatch-windows

The Windows version of KidWatch. It is the Portal app in a desktop window: the Rust side comes from
`kidwatch-portal/src-tauri` (used as a library) and the pages from `kidwatch-portal/ui`. This folder only holds the
Windows shell: window settings (`src-tauri/tauri.conf.json`), the program entry (`src-tauri/src/main.rs`) and the build.
A change to the Portal app's pages or commands therefore reaches both versions.

## What works and what does not
Works on the PC:
* sign in, and see the watch's location on the map, with the battery level and the number of steps
* Locate now, Ring watch and the track history of a day
* see the watch's contact list with the phone numbers (Contacts tab);
* receive messages, and send them: texts, stickers, photos and voice messages, to the watch's family group or to
  the watch alone (each message is marked Group or Direct). A new message makes a sound, shows a count on the Chat
  tab and in the window title, and makes the taskbar button flash.
* call the watch, with picture and sound both ways (checked on 2026-12-26)

Limitations of the PC version:
* **Calls from the watch**: not tested on the PC. Use the Portal to be called by the watch.

## How it is made
Calls and voice messages use the camera and microphone of the PC. Windows asks for them the first time.

The media of a call is done by Agora's native Windows library (4.6.2), set up like the Portal's Android code
(`Calls.kt`): `kidwatch-portal/src-tauri/native/agora_shim.cpp` is a small C++ layer around the library,
`kidwatch-portal/src-tauri/src/nativecall.rs` its commands, and `kidwatch-portal/ui/webcall.js` the page's side. The
library draws the two pictures itself, in child windows of the program's window that the page keeps over its own
boxes. This code is only compiled with the feature `native-calls`, which this project turns on.

The Agora web library was used first (in the page, until 2026-12-26). With it the PC saw and heard the watch and the
watch heard the PC, but the watch showed its waiting picture instead of the PC's camera, whatever was tried (codec,
whole pictures, second stream, call mode). The call service did forward the PC's picture: the watch takes the
picture of a native participant and not of one that comes through the web gateway.

With several cameras, microphones or speakers, the sliders button (beside Sign out, and on the call screen) opens
**Camera and sound** to choose which ones to use; the choice is kept, and can be changed during a call.
What the Portal lacks compared with this: sending photos (it has nothing to pick a file with).

## Build
On Windows only: the call library has a C++ interface that needs Microsoft's compiler. Without a Windows machine,
the "Windows build" workflow on GitHub (`.github/workflows/windows.yml`, started by hand) makes the same zip.

Needed: Rust with the MSVC toolchain (`rustup toolchain install stable-x86_64-pc-windows-msvc`), the Visual Studio
C++ build tools, and Agora's Video SDK for Windows 4.x (from Agora's download page; about 100 MB, not in this
repository) unpacked somewhere.
```powershell
.\build-windows.ps1 -AgoraSdk C:\somewhere\Agora_Native_SDK_for_Windows_FULL\sdk
# -> KidWatch-windows.zip (KidWatch.exe + the 8 DLLs of the call library it needs, about 27 MB)
```
The installer (`npx tauri build`) is not set up for the call library's DLLs: use the zip.

## Use
Unzip, keep the DLLs beside `KidWatch.exe`, and start `KidWatch.exe`. Windows 10 and 11 normally have the
WebView2 runtime it needs; if the window stays empty, install "WebView2 Runtime" from Microsoft.

Sign in with **Import session file** and choose the `session.json` that `kidwatch-cli login` made
(`~/.config/kidwatch/session.json`). Typing the phone number and password also works, but a new sign-in ends the
session of the Portal and of the command line, which would then need the new session file.

The session is kept in `%APPDATA%\fr.hallais.kidwatch\session.json`.
Each call writes what happened (devices, what was sent and received, errors) to
`%APPDATA%\fr.hallais.kidwatch\call.log`: the file to look at when a call has no picture or no sound. The call
library's own log is `agora-native.log` in the same folder.
The chat history is kept without limit in `%APPDATA%\fr.hallais.kidwatch\chat-<account>.jsonl` (the server only
keeps messages for a short time).
Photos and voice messages of the chat are kept for 60 days in `%LOCALAPPDATA%\fr.hallais.kidwatch\media`, so they
are downloaded once.
