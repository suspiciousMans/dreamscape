#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// The desktop executable. The game itself lives in main.rs so the Android
// library (android_lib.rs) can share it.
include!("main.rs");
