use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_log::{Target, TargetKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProviderConfig {
    base_url: String,
    api_key: String,
    model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SettingsConfig {
    hotkey: String,
    theme: String,
    always_on_top: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AppConfig {
    provider: ProviderConfig,
    settings: SettingsConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            provider: ProviderConfig {
                base_url: "https://api.openai.com/v1".to_string(),
                api_key: "".to_string(),
                model: "gpt-4-turbo".to_string(),
            },
            settings: SettingsConfig {
                hotkey: "Alt+Space".to_string(),
                theme: "system".to_string(),
                always_on_top: true,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Debug, Clone, Serialize)]
struct StreamChunk {
    request_id: String,
    delta: String,
}

#[derive(Debug, Clone, Serialize)]
struct StreamError {
    request_id: String,
    message: String,
}

#[derive(Debug, Clone, Serialize)]
struct StreamEnd {
    request_id: String,
}

struct AppState {
    config: Mutex<AppConfig>,
}

fn config_path() -> Result<PathBuf, String> {
    let home = std::env::var("HOME").map_err(|_| "HOME env not set".to_string())?;
    Ok(PathBuf::from(home)
        .join(".config")
        .join("tray-agent")
        .join("config.json"))
}

fn load_or_init_config() -> Result<AppConfig, String> {
    let path = config_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if path.exists() {
        let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let parsed: AppConfig = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        Ok(parsed)
    } else {
        let default = AppConfig::default();
        save_config(&default)?;
        Ok(default)
    }
}

fn save_config(config: &AppConfig) -> Result<(), String> {
    let path = config_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let payload = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    fs::write(&path, payload).map_err(|e| e.to_string())?;
    Ok(())
}

fn validate_config(config: &AppConfig) -> Result<(), String> {
    if config.settings.hotkey.trim().is_empty() {
        return Err("hotkey cannot be empty".to_string());
    }
    if config.provider.base_url.trim().is_empty() {
        return Err("provider.base_url cannot be empty".to_string());
    }
    if config.provider.model.trim().is_empty() {
        return Err("provider.model cannot be empty".to_string());
    }
    Ok(())
}

#[tauri::command]
fn get_config(state: State<'_, AppState>) -> Result<AppConfig, String> {
    let config = state.config.lock().map_err(|_| "config lock poisoned".to_string())?;
    Ok(config.clone())
}

#[tauri::command]
fn set_config(app: AppHandle, state: State<'_, AppState>, config: AppConfig) -> Result<(), String> {
    validate_config(&config)?;
    save_config(&config)?;

    {
        let mut guard = state
            .config
            .lock()
            .map_err(|_| "config lock poisoned".to_string())?;
        *guard = config.clone();
    }

    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_always_on_top(config.settings.always_on_top);
    }

    let _ = app.emit("config-updated", config);
    Ok(())
}

#[tauri::command]
async fn stream_chat(
    app: AppHandle,
    state: State<'_, AppState>,
    messages: Vec<ChatMessage>,
    request_id: String,
) -> Result<(), String> {
    let config = {
        let guard = state
            .config
            .lock()
            .map_err(|_| "config lock poisoned".to_string())?;
        guard.clone()
    };

    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(err) = stream_chat_inner(app_handle.clone(), config, messages, request_id).await {
            let _ = app_handle.emit(
                "chat-stream-error",
                StreamError {
                    request_id: err.0,
                    message: err.1,
                },
            );
        }
    });

    Ok(())
}

async fn stream_chat_inner(
    app: AppHandle,
    config: AppConfig,
    messages: Vec<ChatMessage>,
    request_id: String,
) -> Result<(), (String, String)> {
    let url = format!(
        "{}/chat/completions",
        config.provider.base_url.trim_end_matches('/')
    );
    let client = reqwest::Client::new();
    let payload = serde_json::json!({
        "model": config.provider.model,
        "stream": true,
        "messages": messages,
    });

    let response = client
        .post(url)
        .bearer_auth(config.provider.api_key)
        .json(&payload)
        .send()
        .await
        .map_err(|e| (request_id.clone(), e.to_string()))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err((
            request_id.clone(),
            format!("request failed: {} {}", status, body),
        ));
    }

    let mut buffer = String::new();
    let mut stream = response.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| (request_id.clone(), e.to_string()))?;
        let text = String::from_utf8_lossy(&chunk);
        buffer.push_str(&text);

        while let Some(line_end) = buffer.find('\n') {
            let line = buffer[..line_end].trim().to_string();
            buffer = buffer[line_end + 1..].to_string();

            if !line.starts_with("data: ") {
                continue;
            }

            let data = line.trim_start_matches("data: ").trim();
            if data == "[DONE]" {
                let _ = app.emit(
                    "chat-stream-end",
                    StreamEnd {
                        request_id: request_id.clone(),
                    },
                );
                return Ok(());
            }

            let value: serde_json::Value = match serde_json::from_str(data) {
                Ok(value) => value,
                Err(_) => continue,
            };

            if let Some(content) = value
                .pointer("/choices/0/delta/content")
                .and_then(|v| v.as_str())
            {
                let _ = app.emit(
                    "chat-stream-chunk",
                    StreamChunk {
                        request_id: request_id.clone(),
                        delta: content.to_string(),
                    },
                );
            }
        }
    }

    let _ = app.emit(
        "chat-stream-end",
        StreamEnd {
            request_id: request_id.clone(),
        },
    );

    Ok(())
}

fn build_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let show = MenuItem::with_id(app, "show", "Show", true, None::<&str>)?;
    let hide = MenuItem::with_id(app, "hide", "Hide", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &hide, &quit])?;

    TrayIconBuilder::new()
        .tooltip("Tray Agent")
        .menu(&menu)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "show" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            "hide" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { .. } = event {
                if let Some(window) = tray.app_handle().get_webview_window("main") {
                    let _ = window.is_visible().map(|visible| {
                        if visible {
                            let _ = window.hide();
                        } else {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    });
                }
            }
        })
        .build(app)?;

    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let initial_config = load_or_init_config().unwrap_or_default();

    tauri::Builder::default()
        .manage(AppState {
            config: Mutex::new(initial_config.clone()),
        })
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(
            tauri_plugin_log::Builder::default()
                .level(log::LevelFilter::Info)
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::Webview),
                ])
                .build(),
        )
        .setup(move |app| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_always_on_top(initial_config.settings.always_on_top);
                let _ = window.hide();

                let window_clone = window.clone();
                window.on_window_event(move |event| match event {
                    WindowEvent::Focused(false) => {
                        let _ = window_clone.hide();
                        let _ = window_clone.emit("clear-messages", ());
                    }
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        let _ = window_clone.hide();
                        let _ = window_clone.emit("clear-messages", ());
                    }
                    _ => {}
                });
            }

            build_tray(app).map_err(|e| e.to_string())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_config, set_config, stream_chat])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
