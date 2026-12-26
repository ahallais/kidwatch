# kidwatch-cli

Command-line tool for the 360 / Botslab kids' watch. It signs in with the parent account, keeps the session in a
file, and can then send text messages to the watch (and read its position, history and chat).

```sh
cargo build --release                          # -> target/release/kidwatch-cli
kidwatch-cli login +84 912345678               # asks for the password (or reads $KIDWATCH_PASSWORD)
kidwatch-cli status                            # who is signed in, where the session file is
kidwatch-cli send "Time to come home"          # to the only watch of the account
kidwatch-cli send --to Emma "Dinner is ready"   # to a watch by name or device id
kidwatch-cli send --group "Hello everybody"    # to the family group of the watch, not to the watch alone
kidwatch-cli send-sticker 1014                 # a sticker (1001 to 1024; 1014 = thumbs up)
kidwatch-cli send-image photo.jpg              # a photo (JPEG, at most 1152 pixels a side)
kidwatch-cli send-voice hello.amr              # voice message from a file already in the watch's format
kidwatch-cli send-voice --convert hello.mp3    # any audio file, converted first (needs ffmpeg)
kidwatch-cli convert hello.mp3 hello.amr       # only the conversion
kidwatch-cli fetch-voice <voice_key> in.amr    # download a voice message (voice_key is in `messages`)
kidwatch-cli fetch-image <image_key> photo.jpg  # download a photo of the chat (image_key or small_image_key)
kidwatch-cli messages                          # chat history (JSON)
kidwatch-cli contacts                          # the watch's contact list with phone numbers (JSON)
kidwatch-cli devices | where | locate | history <device_id> <yyyy-mm-dd> | ring
kidwatch-cli wifi-scan                         # Wi-Fi networks the watch sees now (watch must be online)
kidwatch-cli wifi-saved                        # Wi-Fi networks configured on the watch
kidwatch-cli raw POST kids/getinfo device_id=<device_id>
kidwatch-cli logout
```
Run it without arguments for the full list. `--debug` prints every request and decrypted response.

* **Voice messages:** the watch's format is AMR-NB (`.amr`, 8 kHz mono; the phone app uses 5.15 kbit/s), at most
  15 s. `--convert` uses `ffmpeg` to read the file and encodes the AMR itself, so any ffmpeg build will do.
  `--to <watch>` works as for `send`. Sending one has not yet been tried against the real server.
* **Session file:** `~/.config/kidwatch/session.json`, or the path in `$KIDWATCH_SESSION`. It holds the login token:
  keep it private. Later commands reuse it, so the password is needed only once.
* **Servers:** an account lives on one server. `login` tries the global one, then the European one.
* **One session per account:** signing in again (here, in the Portal app or in the phone app) can end the session
  saved earlier. `kidwatch-portal/install-portal.sh` hands this session file to the Portal app.
* It uses the `kidwatch-api` library in `../kidwatch-api`.
