use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_global_shortcut::GlobalShortcutExt;
use tauri_plugin_log::{Target, TargetKind};

#[cfg(target_os = "linux")]
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ProviderKind {
    Openai,
    Anthropic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProviderConfig {
    kind: ProviderKind,
    base_url: String,
    api_key: String,
    model: String,
    max_tokens: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SettingsConfig {
    hotkey: String,
    theme: String,
    always_on_top: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AppConfig {
    providers: HashMap<String, ProviderConfig>,
    default_provider: String,
    settings: SettingsConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LegacyConfig {
    provider: ProviderConfig,
    settings: SettingsConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut providers = HashMap::new();
        providers.insert(
            "default".to_string(),
            ProviderConfig {
                kind: ProviderKind::Openai,
                base_url: "https://api.openai.com/v1".to_string(),
                api_key: "".to_string(),
                model: "gpt-4-turbo".to_string(),
                max_tokens: None,
            },
        );

        Self {
            providers,
            default_provider: "default".to_string(),
            settings: SettingsConfig {
                hotkey: "Win+Alt+E".to_string(),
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
    auto_hide: Mutex<bool>,
    hotkey_generation: AtomicU64,
    #[cfg(target_os = "linux")]
    hotkey_watch: Mutex<Option<tokio::sync::watch::Sender<u64>>>,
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
        if let Ok(parsed) = serde_json::from_str::<AppConfig>(&raw) {
            return Ok(parsed);
        }
        let legacy: LegacyConfig = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let mut providers = HashMap::new();
        providers.insert(
            "default".to_string(),
            ProviderConfig {
                kind: ProviderKind::Openai,
                base_url: legacy.provider.base_url,
                api_key: legacy.provider.api_key,
                model: legacy.provider.model,
                max_tokens: None,
            },
        );
        let upgraded = AppConfig {
            providers,
            default_provider: "default".to_string(),
            settings: legacy.settings,
        };
        save_config(&upgraded)?;
        Ok(upgraded)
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
    if config.default_provider.trim().is_empty() {
        return Err("default_provider cannot be empty".to_string());
    }
    let provider = config
        .providers
        .get(&config.default_provider)
        .ok_or_else(|| "default_provider not found in providers".to_string())?;
    if provider.base_url.trim().is_empty() {
        return Err("provider.base_url cannot be empty".to_string());
    }
    if provider.model.trim().is_empty() {
        return Err("provider.model cannot be empty".to_string());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn is_wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE")
        .map(|value| value.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
}

fn normalize_hotkey_for_plugin(hotkey: &str) -> String {
    hotkey
        .split('+')
        .map(|chunk| {
            let trimmed = chunk.trim();
            if trimmed.is_empty() {
                return String::new();
            }
            let lower = trimmed.to_ascii_lowercase();
            if matches!(lower.as_str(), "win" | "super" | "meta" | "command" | "cmd") {
                if cfg!(target_os = "macos") {
                    "Command".to_string()
                } else if cfg!(target_os = "linux") {
                    "Super".to_string()
                } else {
                    "Win".to_string()
                }
            } else if matches!(lower.as_str(), "ctrl" | "control") {
                "Ctrl".to_string()
            } else if matches!(lower.as_str(), "alt" | "option") {
                "Alt".to_string()
            } else if lower == "shift" {
                "Shift".to_string()
            } else {
                trimmed.to_string()
            }
        })
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(target_os = "linux")]
fn to_xdg_shortcut(hotkey: &str) -> Option<String> {
    let mut modifiers: Vec<&str> = Vec::new();
    let mut key: Option<String> = None;

    for chunk in hotkey.split('+') {
        let trimmed = chunk.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => modifiers.push("CTRL"),
            "alt" | "option" => modifiers.push("ALT"),
            "shift" => modifiers.push("SHIFT"),
            "win" | "super" | "meta" | "command" | "cmd" => modifiers.push("LOGO"),
            "esc" => key = Some("Escape".to_string()),
            "enter" => key = Some("Return".to_string()),
            "space" => key = Some("space".to_string()),
            _ => {
                if trimmed.len() == 1 {
                    key = Some(trimmed.to_ascii_uppercase());
                } else {
                    key = Some(trimmed.to_string());
                }
            }
        }
    }

    let key = key?;
    let mut parts: Vec<String> = modifiers.iter().map(|item| (*item).to_string()).collect();
    parts.push(key);
    Some(parts.join("+"))
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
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

fn register_hotkey_plugin(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let normalized = normalize_hotkey_for_plugin(hotkey);
    app.global_shortcut()
        .unregister_all()
        .map_err(|e| e.to_string())?;
    let app_handle = app.clone();
    app.global_shortcut()
        .on_shortcut(normalized.as_str(), move |app, _shortcut, _event| {
            toggle_main_window(app);
            let _ = app_handle.emit("hotkey-triggered", ());
        })
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
async fn register_hotkey_wayland(
    app: AppHandle,
    hotkey: String,
    generation: u64,
    mut cancel: tokio::sync::watch::Receiver<u64>,
) -> Result<(), String> {
    let shortcut = to_xdg_shortcut(&hotkey).ok_or_else(|| "invalid hotkey format".to_string())?;
    let shortcuts = GlobalShortcuts::new().await.map_err(|e| e.to_string())?;
    let session = shortcuts.create_session().await.map_err(|e| e.to_string())?;
    let request = shortcuts
        .bind_shortcuts(
            &session,
            &[NewShortcut::new("toggle", "Toggle Tray Agent").preferred_trigger(Some(
                shortcut.as_str(),
            ))],
            None,
        )
        .await
        .map_err(|e| e.to_string())?;
    let _ = request.response().map_err(|e| e.to_string())?;

    let mut activated = shortcuts.receive_activated().await.map_err(|e| e.to_string())?;
    loop {
        tokio::select! {
            event = activated.next() => {
                let Some(_event) = event else { break };
                toggle_main_window(&app);
            }
            changed = cancel.changed() => {
                if changed.is_err() {
                    break;
                }
                if *cancel.borrow() != generation {
                    break;
                }
            }
        }
    }

    Ok(())
}

#[cfg(target_os = "linux")]
fn register_hotkey(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let generation = app
        .state::<AppState>()
        .hotkey_generation
        .fetch_add(1, Ordering::SeqCst)
        .wrapping_add(1);

    if is_wayland() {
        let _ = app.global_shortcut().unregister_all();
        let (tx, rx) = tokio::sync::watch::channel(generation);
        if let Ok(mut guard) = app.state::<AppState>().hotkey_watch.lock() {
            *guard = Some(tx);
        }
        let app_handle = app.clone();
        let hotkey = hotkey.to_string();
        tauri::async_runtime::spawn(async move {
            if let Err(err) =
                register_hotkey_wayland(app_handle.clone(), hotkey, generation, rx).await
            {
                let _ = app_handle.emit("hotkey-error", err);
            }
        });
        Ok(())
    } else {
        if let Ok(mut guard) = app.state::<AppState>().hotkey_watch.lock() {
            *guard = None;
        }
        register_hotkey_plugin(app, hotkey)
    }
}

#[cfg(not(target_os = "linux"))]
fn register_hotkey(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let _ = app
        .state::<AppState>()
        .hotkey_generation
        .fetch_add(1, Ordering::SeqCst);
    register_hotkey_plugin(app, hotkey)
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

    register_hotkey(&app, &config.settings.hotkey)?;

    let _ = app.emit("config-updated", config);
    Ok(())
}

#[tauri::command]
fn set_auto_hide(state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    let mut guard = state
        .auto_hide
        .lock()
        .map_err(|_| "auto_hide lock poisoned".to_string())?;
    *guard = enabled;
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
    let provider = config
        .providers
        .get(&config.default_provider)
        .cloned()
        .ok_or_else(|| "default_provider not found in providers".to_string())?;

    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(err) =
            stream_chat_inner(app_handle.clone(), provider, messages, request_id).await
        {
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
    provider: ProviderConfig,
    messages: Vec<ChatMessage>,
    request_id: String,
) -> Result<(), (String, String)> {
    let client = reqwest::Client::new();
    let response = match provider.kind {
        ProviderKind::Openai => {
            let url = format!(
                "{}/chat/completions",
                provider.base_url.trim_end_matches('/')
            );
            let payload = serde_json::json!({
                "model": provider.model,
                "stream": true,
                "messages": messages,
            });
            client
                .post(url)
                .bearer_auth(provider.api_key)
                .json(&payload)
                .send()
                .await
                .map_err(|e| (request_id.clone(), e.to_string()))?
        }
        ProviderKind::Anthropic => {
            let url = format!("{}/messages", provider.base_url.trim_end_matches('/'));
            let max_tokens = provider.max_tokens.unwrap_or(1024);
            let payload = serde_json::json!({
                "model": provider.model,
                "stream": true,
                "max_tokens": max_tokens,
                "messages": messages,
            });
            client
                .post(url)
                .header("x-api-key", provider.api_key)
                .header("anthropic-version", "2023-06-01")
                .json(&payload)
                .send()
                .await
                .map_err(|e| (request_id.clone(), e.to_string()))?
        }
    };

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
            let line = buffer[..line_end].trim_end_matches('\r').trim().to_string();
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
                continue;
            }

            if let Some(kind) = value.get("type").and_then(|v| v.as_str()) {
                if kind == "content_block_delta" {
                    if let Some(text) = value
                        .pointer("/delta/text")
                        .and_then(|v| v.as_str())
                    {
                        let _ = app.emit(
                            "chat-stream-chunk",
                            StreamChunk {
                                request_id: request_id.clone(),
                                delta: text.to_string(),
                            },
                        );
                    }
                }
                if kind == "message_stop" {
                    let _ = app.emit(
                        "chat-stream-end",
                        StreamEnd {
                            request_id: request_id.clone(),
                        },
                    );
                    return Ok(());
                }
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
    let settings = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &settings, &quit])?;
    let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png"))?;

    TrayIconBuilder::new()
        .tooltip("Tray Agent")
        .icon(icon)
        .menu(&menu)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "show" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            "settings" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                    let _ = window.emit("open-settings", ());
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
            auto_hide: Mutex::new(true),
            hotkey_generation: AtomicU64::new(0),
            #[cfg(target_os = "linux")]
            hotkey_watch: Mutex::new(None),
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

                let app_handle = app.handle().clone();
                let window_clone = window.clone();
                window.on_window_event(move |event| match event {
                    WindowEvent::Focused(false) => {
                        let allow_hide = app_handle
                            .state::<AppState>()
                            .auto_hide
                            .lock()
                            .map(|guard| *guard)
                            .unwrap_or(true);
                        if allow_hide {
                            let _ = window_clone.hide();
                            let _ = window_clone.emit("clear-messages", ());
                        }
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
            register_hotkey(app.handle(), &initial_config.settings.hotkey)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            set_config,
            set_auto_hide,
            stream_chat
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
