mod grpc_server;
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

use crate::mdns::{discover_lan_ipv4s, MdnsAdvertiser};
use crate::profiles::{AppShortcutProfile, StylusButtonAction};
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
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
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
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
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
            list_adb_devices,
            connect_adb_usb,
            kill_adb,
            open_pen_test_window,
        ])
        .run(tauri::generate_context!())
        .expect("error while running OpenTabletLink Server");
}
