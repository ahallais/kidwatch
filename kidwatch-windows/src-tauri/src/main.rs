// No console window behind the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Calls are done by the page here (kidwatch-portal/ui/webcall.js).
    kidwatch_lib::run_with(tauri::generate_context!(), true)
}
