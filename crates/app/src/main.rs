//! Runs the app on computers. Everything is in `lib.rs`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    rustatsu_app_lib::run();
}
