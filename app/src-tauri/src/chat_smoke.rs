//! Windows process fixture. The parent supplies an isolated host, WebView data
//! directory and APPDATA and checks the worker independently between launches.
use super::*;

#[tauri::command]
async fn observe_turn() -> Result<(), &'static str> {
    // Pause the script while an independent CLI reads the host, session and turn.
    let dir = PathBuf::from(std::env::var_os("AC_CHAT_TEST_DIR").unwrap());
    let phase = std::env::var("AC_CHAT_TEST_PHASE").unwrap();
    std::fs::write(dir.join(format!("{phase}.waiting")), "").unwrap();
    for _ in 0..200 {
        if dir.join(format!("{phase}.observed")).is_file() {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    Err("CLI sample timed out")
}

#[tauri::command]
fn finish_chat_check(app: tauri::AppHandle, result: String) {
    println!("chat smoke: {result}");
    app.exit(if result == "passed" { 0 } else { 1 });
}

#[test]
#[ignore = "Run with node app/tests/managed-chat-windows.mjs after building the frontend"]
fn embedded_chat() {
    let dir = PathBuf::from(std::env::var_os("AC_CHAT_TEST_DIR").unwrap());
    assert!(dir.is_absolute() && dir.is_dir());
    assert_eq!(dir, PathBuf::from(std::env::var_os("APPDATA").unwrap()));
    let phase = std::env::var("AC_CHAT_TEST_PHASE").unwrap();
    assert!(matches!(phase.as_str(), "open" | "resume" | "close"));
    let _ = desktop_endpoint().unwrap();
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    context.config_mut().identifier = "test.local.managed-chat".into();
    let script = format!(
        "window.chatCheck = {};\n{}",
        serde_json::json!({"dir":dir,"phase":phase}),
        include_str!("../../tests/chat-smoke.js")
    );
    let app = tauri::Builder::default()
        .any_thread()
        .manage(BoardHandle(Arc::new(Mutex::new(Board::default()))))
        .manage(inbox::Pilot::default())
        .invoke_handler(tauri::generate_handler![
            terminals::terminals_available,
            terminals::terminal_call,
            chats::chat_profiles,
            chats::chat_call,
            snapshot,
            inbox::inbox_pilot,
            get_app_state,
            set_app_state,
            observe_turn,
            finish_chat_check
        ])
        .setup(move |app| {
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default())
                .inner_size(if phase == "resume" { 320.0 } else { 420.0 }, 560.0)
                .visible(false)
                .focused(false)
                .data_directory(dir.join("WebView"))
                .initialization_script(script)
                .build()?;
            Ok(())
        })
        .build(context)
        .unwrap();
    assert_eq!(app.run_return(|_, _| {}), 0);
}
