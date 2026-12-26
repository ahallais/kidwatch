// No console window behind the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The media of a call is done by Agora's native library (kidwatch-portal/src-tauri/src/nativecall.rs).
    kidwatch_lib::run_with(tauri::generate_context!(), true)
}
