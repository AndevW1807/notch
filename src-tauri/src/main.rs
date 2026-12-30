// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

fn main() {
    if let Err(error) = notch_lib::run() {
        tracing::error!(error = %error, "la aplicación terminó con error");
        std::process::exit(1);
    }
}
