// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The hidden host has its own lifetime. It must never toggle the tray,
    // contend for the desktop's instance lock, or start another webview.
    #[cfg(windows)]
    if std::env::args_os()
        .skip(1)
        .eq([std::ffi::OsString::from("serve")])
    {
        let result =
            tauri::async_runtime::block_on(async { ac_host::Endpoint::current()?.serve().await });
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }
    app_lib::run()
}
