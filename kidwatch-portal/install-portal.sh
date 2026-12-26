#!/bin/sh
# Installs KidWatch.apk on the Portal+ connected over adb and hands it the session made with
# kidwatch-cli (~/.config/kidwatch/session.json), so there is no password to type on the Portal.
# The app reads that file only while it is not signed in.
set -e
cd "$(dirname "$0")"
. ./env.sh
pkg=fr.hallais.kidwatch
adb install -r KidWatch.apk
session="${KIDWATCH_SESSION:-${XDG_CONFIG_HOME:-$HOME/.config}/kidwatch/session.json}"
if [ -f "$session" ]; then
  adb shell mkdir -p "/sdcard/Android/data/$pkg/files"
  adb push "$session" "/sdcard/Android/data/$pkg/files/session.json"
fi
adb shell am start -n "$pkg/.MainActivity"
