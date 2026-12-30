mod grpc_server;
mod handwriting_ink;
mod handwriting_watch;
mod inject;
mod mdns;
mod metrics;
mod monitor;
mod profiles;
mod proto;
mod security;
mod state;
mod usb;
mod window_watch;

use crate::handwriting_ink::{
    InkStrokePointDto, RecognitionResultDto,
};
use crate::handwriting_watch::{
    apply_no_activate_window_style, hide_pad_window, move_pad_no_activate, preview_pad_placement,
    show_pad_no_activate, HandwritingOverlayAction, HandwritingWatcher,
};
use crate::mdns::{discover_lan_ipv4s, MdnsAdvertiser};
use crate::profiles::{AppShortcutProfile, HandwritingConfig, StylusButtonAction};
use crate::security::SecurityManager;
use crate::state::{ServerState, ServerStatusDto, LAN_PORT, USB_LOOPBACK_PORT};
use crate::usb::AdbOverview;
use crate::window_watch::ForegroundWindowWatcher;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

#[derive(Debug, Clone, Serialize)]
pub struct PairingPayloadDto {
    pub pair_url: String,
    pub short_code: String,
    pub expires_at_unix: u64,
    pub cert_fingerprint: String,
    pub lan_ips: Vec<String>,
    pub lan_port: u16,
}

struct AppContext {
    state: Arc<ServerState>,
    _mdns: Option<MdnsAdvertiser>,
}

#[tauri::command]
fn get_server_status(ctx: tauri::State<'_, AppContext>) -> ServerStatusDto {
    ctx.state.status_dto()
}

#[tauri::command]
fn issue_pairing(ctx: tauri::State<'_, AppContext>) -> PairingPayloadDto {
    let pending = ctx.state.security.issue_pairing();
    let ips = discover_lan_ipv4s();
    *ctx.state.lan_ips.write() = ips.clone();
    let pair_url =
        ctx.state
            .security
            .build_pair_url(&ctx.state.server_name, &ips, LAN_PORT, &pending);
    PairingPayloadDto {
        pair_url,
        short_code: pending.short_code,
        expires_at_unix: pending.expires_at_unix,
        cert_fingerprint: ctx.state.security.cert_fingerprint(),
        lan_ips: ips.into_iter().map(|ip| ip.to_string()).collect(),
        lan_port: LAN_PORT,
    }
}

#[tauri::command]
fn remove_paired_device(ctx: tauri::State<'_, AppContext>, client_id: String) -> bool {
    ctx.state.security.remove_paired_device(&client_id)
}

#[tauri::command]
fn reset_security(ctx: tauri::State<'_, AppContext>) -> Result<ServerStatusDto, String> {
    let ips = discover_lan_ipv4s();
    ctx.state
        .security
        .reset_all(&ips)
        .map_err(|e| e.to_string())?;
    Ok(ctx.state.status_dto())
}

#[tauri::command]
fn refresh_monitors(ctx: tauri::State<'_, AppContext>) -> ServerStatusDto {
    ctx.state.refresh_monitors();
    ctx.state.status_dto()
}

#[tauri::command]
fn select_monitor(ctx: tauri::State<'_, AppContext>, index: i32) -> ServerStatusDto {
    ctx.state.set_selected_monitor(index);
    ctx.state.status_dto()
}

#[tauri::command]
fn set_pen_backend(ctx: tauri::State<'_, AppContext>, backend: String) -> Result<ServerStatusDto, String> {
    ctx.state.set_pen_backend(&backend)?;
    Ok(ctx.state.status_dto())
}

#[tauri::command]
fn set_pressure_sensitivity(ctx: tauri::State<'_, AppContext>, sensitivity: f32) -> ServerStatusDto {
    ctx.state.set_pressure_sensitivity(sensitivity);
    ctx.state.status_dto()
}

#[tauri::command]
fn upsert_app_profile(
    ctx: tauri::State<'_, AppContext>,
    profile: AppShortcutProfile,
) -> Result<ServerStatusDto, String> {
    ctx.state.upsert_app_profile(profile)?;
    Ok(ctx.state.status_dto())
}

#[tauri::command]
fn delete_app_profile(
    ctx: tauri::State<'_, AppContext>,
    id: String,
) -> Result<ServerStatusDto, String> {
    ctx.state.delete_app_profile(&id)?;
    Ok(ctx.state.status_dto())
}

#[tauri::command]
fn reset_default_profiles(ctx: tauri::State<'_, AppContext>) -> Result<ServerStatusDto, String> {
    ctx.state.reset_default_profiles()?;
    Ok(ctx.state.status_dto())
}

#[tauri::command]
fn set_global_stylus_buttons(
    ctx: tauri::State<'_, AppContext>,
    buttons: HashMap<String, StylusButtonAction>,
) -> Result<ServerStatusDto, String> {
    ctx.state.set_global_stylus_buttons(buttons)?;
    Ok(ctx.state.status_dto())
}

#[derive(Debug, Clone, Serialize)]
struct HandwritingOpenedPayload {
    is_password: bool,
    auto_commit_ms: u32,
    recognizer_name: String,
    installed_recognizers: Vec<handwriting_ink::RecognizerInfoDto>,
}

#[tauri::command]
fn set_handwriting_config(
    app: tauri::AppHandle,
    ctx: tauri::State<'_, AppContext>,
    config: HandwritingConfig,
) -> Result<ServerStatusDto, String> {
    let saved = ctx.state.set_handwriting_config(config)?;
    if !saved.enabled {
        if let Some(watcher) = ctx.state.handwriting_watcher.read().as_ref() {
            watcher.set_pad_visible(false);
            hide_pad_window(watcher.pad_hwnd());
        }
    }
    let dto = ctx.state.status_dto();
    let _ = app.emit("server-status", &dto);
    Ok(dto)
}

#[tauri::command]
async fn recognize_handwriting(
    ctx: tauri::State<'_, AppContext>,
    strokes: Vec<Vec<InkStrokePointDto>>,
    recognizer_name: Option<String>,
) -> Result<RecognitionResultDto, String> {
    let preferred = recognizer_name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| ctx.state.profiles.handwriting_config().recognizer_name);
    tokio::task::spawn_blocking(move || {
        handwriting_ink::recognize_strokes(&strokes, Some(&preferred))
    })
    .await
    .map_err(|e| format!("recognition task failed: {e}"))?
}

#[tauri::command]
fn commit_handwriting_text(ctx: tauri::State<'_, AppContext>, text: String) {
    let (target_hwnd, pad_hwnd) = ctx
        .state
        .handwriting_watcher
        .read()
        .as_ref()
        .map(|w| (w.target_hwnd(), w.pad_hwnd()))
        .unwrap_or((0, 0));
    handwriting_ink::inject_unicode_text(&text, target_hwnd, pad_hwnd);
}

#[tauri::command]
fn replace_handwriting_text(
    ctx: tauri::State<'_, AppContext>,
    delete_chars: usize,
    new_text: String,
) {
    let (target_hwnd, pad_hwnd) = ctx
        .state
        .handwriting_watcher
        .read()
        .as_ref()
        .map(|w| (w.target_hwnd(), w.pad_hwnd()))
        .unwrap_or((0, 0));
    handwriting_ink::inject_backspaces(delete_chars, target_hwnd, pad_hwnd);
    handwriting_ink::inject_unicode_text(&new_text, target_hwnd, pad_hwnd);
}

#[tauri::command]
fn handwriting_key_action(ctx: tauri::State<'_, AppContext>, action: String) {
    let vk = match action.as_str() {
        "backspace" => 0x08u16,
        "enter" => 0x0Du16,
        "space" => 0x20u16,
        _ => return,
    };
    let (target_hwnd, pad_hwnd) = ctx
        .state
        .handwriting_watcher
        .read()
        .as_ref()
        .map(|w| (w.target_hwnd(), w.pad_hwnd()))
        .unwrap_or((0, 0));
    handwriting_ink::inject_vk_tap(vk, target_hwnd, pad_hwnd);
}

#[tauri::command]
fn hide_handwriting_pad(ctx: tauri::State<'_, AppContext>) {
    if let Some(watcher) = ctx.state.handwriting_watcher.read().as_ref() {
        watcher.set_pad_visible(false);
        hide_pad_window(watcher.pad_hwnd());
    }
}

#[tauri::command]
fn move_handwriting_pad(ctx: tauri::State<'_, AppContext>, dx: i32, dy: i32) {
    if let Some(watcher) = ctx.state.handwriting_watcher.read().as_ref() {
        move_pad_no_activate(watcher.pad_hwnd(), dx, dy);
    }
}

#[tauri::command]
fn show_handwriting_pad_preview(
    app: tauri::AppHandle,
    ctx: tauri::State<'_, AppContext>,
) -> Result<(), String> {
    let Some(watcher) = ctx.state.handwriting_watcher.read().clone() else {
        return Err("Handwriting watcher not initialized".into());
    };
    let pad_hwnd = watcher.pad_hwnd();
    if pad_hwnd == 0 {
        return Err("Handwriting pad window not available".into());
    }
    let (x, y, w, h) = preview_pad_placement();
    // Remember current foreground window so typing into the Settings test box works too
    #[cfg(windows)]
    unsafe {
        let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        if !fg.0.is_null() && (fg.0 as isize) != pad_hwnd {
            watcher.set_target_hwnd(fg.0 as isize);
        }
    }
    watcher.set_preview_mode(true);
    watcher.set_pad_visible(true);
    show_pad_no_activate(pad_hwnd, x, y, w, h);
    let cfg = ctx.state.profiles.handwriting_config();
    let payload = HandwritingOpenedPayload {
        is_password: false,
        auto_commit_ms: cfg.auto_commit_ms,
        recognizer_name: cfg.recognizer_name,
        installed_recognizers: ctx.state.installed_recognizers.clone(),
    };
    let _ = app.emit_to("handwriting", "handwriting-pad-opened", &payload);
    Ok(())
}

#[tauri::command]
fn list_adb_devices() -> AdbOverview {
    usb::list_adb_devices(USB_LOOPBACK_PORT)
}

#[tauri::command]
fn connect_adb_usb(serial: String) -> Result<String, String> {
    usb::setup_adb_reverse(&serial, USB_LOOPBACK_PORT)
}

#[tauri::command]
fn kill_adb() -> Result<(), String> {
    usb::kill_adb_server()
}

#[tauri::command]
async fn open_pen_test_window(app: tauri::AppHandle) -> Result<(), String> {
    create_or_focus_pen_test(&app)
}

fn show_or_recreate_main_window(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(w) = WebviewWindowBuilder::new(
            &app_handle,
            "main",
            WebviewUrl::App("index.html".into()),
        )
        .title("OpenTabletLink Server")
        .inner_size(1360.0, 840.0)
        .min_inner_size(1020.0, 680.0)
        .resizable(true)
        .center()
        .build()
        {
            let _ = w.show();
            let _ = w.set_focus();
        }
    });
}

fn create_or_focus_pen_test(app: &tauri::AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("pen-test") {
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(
        app,
        "pen-test",
        WebviewUrl::App("index.html?mode=pen-test".into()),
    )
    .title("OpenTabletLink — Pen Test Canvas")
    .inner_size(860.0, 620.0)
    .resizable(true)
    .center()
    .build()
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn run() {
    // Must be called BEFORE enumerating monitors so Windows returns physical pixels (e.g. 2560x1600)
    // instead of DPI-virtualized logical coordinates (e.g. 1707x1067 at 150% scale).
    monitor::enable_per_monitor_dpi_awareness();

    let _ = rustls::crypto::ring::default_provider().install_default();
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();

    let lan_ips = discover_lan_ipv4s();
    let security =
        Arc::new(SecurityManager::load_or_init(&lan_ips).expect("initialize security secrets"));
    let server_state = Arc::new(ServerState::new(security.clone(), lan_ips.clone()));

    let mdns = MdnsAdvertiser::start(
        &server_state.server_name,
        &security.server_id(),
        &security.cert_fingerprint(),
        LAN_PORT,
        &lan_ips,
    )
    .ok();

    let state_for_setup = server_state.clone();

    tauri::Builder::default()
        .manage(AppContext {
            state: server_state,
            _mdns: mdns,
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    // Hide to system tray instead of destroying the main window, so clicking
                    // the tray icon or "Open OpenTabletLink" restores it cleanly while the
                    // background server (and hidden handwriting overlay) stays running.
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            // Re-sync monitor bounds once Tauri's event loop & DPI context are active
            state_for_setup.refresh_monitors();

            // Start foreground window listener and push updates immediately to both UI & tablet
            let watch_state = state_for_setup.clone();
            let watch_app = app.handle().clone();
            let watcher = ForegroundWindowWatcher::start(move |fg_info| {
                watch_state.on_foreground_app_changed(fg_info);
                let dto = watch_state.status_dto();
                let _ = watch_app.emit("server-status", &dto);
            });
            app.manage(watcher);

            // Pre-create the hidden non-activating floating handwriting pad window
            let pad_hwnd_raw: isize = match WebviewWindowBuilder::new(
                app,
                "handwriting",
                WebviewUrl::App("index.html?mode=handwriting".into()),
            )
            .title("OpenTabletLink — Handwriting")
            .inner_size(540.0, 225.0)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .resizable(false)
            .shadow(false)
            .build()
            {
                Ok(win) => {
                    #[cfg(windows)]
                    let raw = win.hwnd().map(|h| h.0 as isize).unwrap_or(0);
                    #[cfg(not(windows))]
                    let raw = 0isize;
                    apply_no_activate_window_style(raw);
                    raw
                }
                Err(e) => {
                    tracing::warn!("handwriting: failed to create floating pad window: {e}");
                    0
                }
            };

            // Start UIA input-box detector & wire it to stylus taps and the floating pad window
            let hw_initial_enabled = state_for_setup.profiles.handwriting_config().enabled;
            let hw_state = state_for_setup.clone();
            let hw_app = app.handle().clone();
            let hw_watcher = Arc::new(HandwritingWatcher::start(
                hw_initial_enabled,
                move |action| match action {
                    HandwritingOverlayAction::Show {
                        x_px,
                        y_px,
                        width_px,
                        height_px,
                        is_password,
                        ..
                    } => {
                        show_pad_no_activate(pad_hwnd_raw, x_px, y_px, width_px, height_px);
                        let cfg = hw_state.profiles.handwriting_config();
                        let payload = HandwritingOpenedPayload {
                            is_password,
                            auto_commit_ms: cfg.auto_commit_ms,
                            recognizer_name: cfg.recognizer_name,
                            installed_recognizers: hw_state.installed_recognizers.clone(),
                        };
                        let _ = hw_app.emit_to("handwriting", "handwriting-pad-opened", &payload);
                    }
                    HandwritingOverlayAction::Hide => {
                        hide_pad_window(pad_hwnd_raw);
                        let _ = hw_app.emit_to("handwriting", "handwriting-pad-hidden", ());
                    }
                },
            ));
            hw_watcher.set_pad_hwnd(pad_hwnd_raw);
            state_for_setup.set_handwriting_watcher(hw_watcher);

            // Start dual-port gRPC servers inside Tauri's async runtime
            let bg_state = state_for_setup.clone();
            tauri::async_runtime::spawn(async move {
                grpc_server::spawn_dual_grpc_servers(bg_state);
            });

            // Forward live pen samples to frontend (Pen Test canvas & live monitor)
            let sample_app = app.handle().clone();
            let mut sample_rx = state_for_setup.pen_sample_tx.subscribe();
            tauri::async_runtime::spawn(async move {
                while let Ok(sample) = sample_rx.recv().await {
                    let _ = sample_app.emit("pen-sample", &sample);
                }
            });

            // Periodic status push to frontend (1 Hz)
            let status_app = app.handle().clone();
            let status_state = state_for_setup.clone();
            tauri::async_runtime::spawn(async move {
                let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
                loop {
                    tick.tick().await;
                    let dto = status_state.status_dto();
                    let _ = status_app.emit("server-status", &dto);
                }
            });

            // System tray icon & menu
            let show_item = MenuItem::with_id(app, "show", "Open OpenTabletLink", true, None::<&str>)?;
            let pen_test_item = MenuItem::with_id(app, "pen_test", "Pen Test Canvas", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit Server", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &pen_test_item, &quit_item])?;

            let mut tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("OpenTabletLink Server")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        show_or_recreate_main_window(app);
                    }
                    "pen_test" => {
                        let app_handle = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = create_or_focus_pen_test(&app_handle);
                        });
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_or_recreate_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            let _ = tray.build(app);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_server_status,
            issue_pairing,
            remove_paired_device,
            reset_security,
            refresh_monitors,
            select_monitor,
            set_pen_backend,
            set_pressure_sensitivity,
            upsert_app_profile,
            delete_app_profile,
            reset_default_profiles,
            set_global_stylus_buttons,
            set_handwriting_config,
            recognize_handwriting,
            commit_handwriting_text,
            replace_handwriting_text,
            handwriting_key_action,
            hide_handwriting_pad,
            move_handwriting_pad,
            show_handwriting_pad_preview,
            list_adb_devices,
            connect_adb_usb,
            kill_adb,
            open_pen_test_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running OpenTabletLink Server");
}
