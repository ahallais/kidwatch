#!/bin/sh
# Builds the Windows program on Linux, in a Docker container (see Dockerfile), and packs it as
# KidWatch-windows.zip next to this script: KidWatch.exe and the WebView2Loader.dll it needs beside it.
# On a Windows machine use instead: npm install && npx tauri build   (gives an installer).
set -e
cd "$(dirname "$0")"
root=$(cd .. && pwd)
target=x86_64-pc-windows-gnu
docker build -q -t kidwatch-windows-build . >/dev/null
mkdir -p "$root/target/windows-cross/cargo-home"
docker run --rm --user "$(id -u):$(id -g)" \
  -v "$root":/src -w /src \
  -e CARGO_HOME=/src/target/windows-cross/cargo-home \
  -e CARGO_TARGET_DIR=/src/target/windows-cross \
  kidwatch-windows-build \
  cargo build --release -p kidwatch-windows --target $target --features tauri/custom-protocol
out="$root/target/windows-cross/$target/release"
rm -rf dist KidWatch-windows.zip
mkdir -p dist/KidWatch
cp "$out/KidWatch.exe" dist/KidWatch/
dll=$(find "$out" -name WebView2Loader.dll | head -1)
[ -n "$dll" ] || { echo "WebView2Loader.dll not found in $out" >&2; exit 1; }
cp "$dll" dist/KidWatch/
(cd dist && python3 -m zipfile -c ../KidWatch-windows.zip KidWatch)
ls -l KidWatch-windows.zip dist/KidWatch
