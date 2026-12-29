use crate::handwriting_ink::{
    choose_default_recognizer, list_recognizers, RecognizerInfoDto,
};
use crate::handwriting_watch::HandwritingWatcher;
use crate::inject::InputInjector;
use crate::metrics::{LinkMetricsSnapshot, LinkStallMeter};
use crate::monitor::{enumerate_monitors, MonitorDescriptor};
use crate::profiles::{
    AppShortcutProfile, HandwritingConfig, ProfileManager, StylusButtonAction,
};
use crate::proto::otl::{
    ForegroundApp, LinkQuality, MonitorInfo, OperatingSystem, PenBackend, ServerInfo, ShortcutSpec,
};
use crate::security::{PairedDevice, SecurityManager};
use crate::window_watch::{is_osu_process_name, is_osu_process_running, ForegroundAppInfo};
use parking_lot::RwLock;
use serde::Serialize;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use tokio::sync::broadcast;

pub const LAN_PORT: u16 = 57111;
pub const USB_LOOPBACK_PORT: u16 = 57112;
pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct ConnectedClient {
    pub client_id: String,
    pub client_name: String,
    pub transport_mode: String, // "wifi" | "usb"
    pub peer_addr: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PenSampleEvent {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub tip_down: bool,
    pub in_range: bool,
    pub barrel: bool,
    pub eraser: bool,
    pub mode: String, // "pen" | "osu_abs"
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerStatusDto {
    pub server_id: String,
    pub server_name: String,
    pub cert_fingerprint: String,
    pub lan_ips: Vec<String>,
    pub lan_port: u16,
    pub usb_port: u16,
    pub monitors: Vec<MonitorDescriptor>,
    pub selected_monitor_index: i32,
    pub active_pen_backend: String,
    pub synthetic_pen_available: bool,
    pub subpixel_pen_available: bool,
    pub vmulti_available: bool,
    pub pressure_sensitivity: f32,
    pub connected_client: Option<ConnectedClient>,
    pub paired_devices: Vec<PairedDevice>,
    pub link_metrics: LinkMetricsSnapshot,
    pub server_running: bool,
    pub server_error: Option<String>,
    pub foreground_app: Option<ForegroundAppInfo>,
    pub active_profile_id: Option<String>,
    pub active_profile_name: Option<String>,
    pub recent_apps: Vec<ForegroundAppInfo>,
    pub app_profiles: Vec<AppShortcutProfile>,
    pub global_stylus_buttons: HashMap<String, StylusButtonAction>,
    pub handwriting_config: HandwritingConfig,
    pub installed_recognizers: Vec<RecognizerInfoDto>,
    pub osu_running: bool,
}

pub struct ServerState {
    pub server_name: String,
    pub lan_ips: RwLock<Vec<IpAddr>>,
    pub security: Arc<SecurityManager>,
    pub injector: Arc<InputInjector>,
    pub metrics: Arc<LinkStallMeter>,
    pub profiles: Arc<ProfileManager>,
    pub installed_recognizers: Vec<RecognizerInfoDto>,
    pub handwriting_watcher: RwLock<Option<Arc<HandwritingWatcher>>>,
    pub monitors: RwLock<Vec<MonitorDescriptor>>,
    pub selected_monitor_index: RwLock<i32>,
    pub pressure_sensitivity: RwLock<f32>,
    pub connected_client: RwLock<Option<ConnectedClient>>,
    pub server_running: RwLock<bool>,
    pub server_error: RwLock<Option<String>>,
    pub foreground_app: RwLock<Option<ForegroundAppInfo>>,
    pub recent_apps: RwLock<Vec<ForegroundAppInfo>>,
    pub osu_running: RwLock<bool>,
    pub server_info_tx: broadcast::Sender<ServerInfo>,
    pub link_quality_tx: broadcast::Sender<LinkQuality>,
    pub pen_sample_tx: broadcast::Sender<PenSampleEvent>,
}

impl ServerState {
    pub fn new(security: Arc<SecurityManager>, lan_ips: Vec<IpAddr>) -> Self {
        let server_name = hostname::get()
            .ok()
            .and_then(|h| h.into_string().ok())
            .unwrap_or_else(|| "OpenTabletLink-PC".to_string());

        let monitors = enumerate_monitors();
        let primary_idx = monitors
            .iter()
            .find(|m| m.is_primary)
            .map(|m| m.index as i32)
            .unwrap_or(0);

        let injector = Arc::new(InputInjector::new(monitors.clone(), primary_idx));
        let profiles = Arc::new(ProfileManager::load_or_init());
        let installed_recognizers = list_recognizers();
        // Auto-select default recognizer on first init if not explicitly chosen yet
        let mut hw_cfg = profiles.handwriting_config();
        if hw_cfg.recognizer_name.is_empty() && !installed_recognizers.is_empty() {
            hw_cfg.recognizer_name = choose_default_recognizer(&installed_recognizers);
            let _ = profiles.set_handwriting_config(hw_cfg);
        }
        injector.set_stylus_button_actions(profiles.resolve_stylus_buttons(None, None));
        let (server_info_tx, _) = broadcast::channel(32);
        let (link_quality_tx, _) = broadcast::channel(32);
        let (pen_sample_tx, _) = broadcast::channel(256);

        Self {
            server_name,
            lan_ips: RwLock::new(lan_ips),
            security,
            injector,
            metrics: Arc::new(LinkStallMeter::new()),
            profiles,
            installed_recognizers,
            handwriting_watcher: RwLock::new(None),
            monitors: RwLock::new(monitors),
            selected_monitor_index: RwLock::new(primary_idx),
            pressure_sensitivity: RwLock::new(1.0),
            connected_client: RwLock::new(None),
            server_running: RwLock::new(false),
            server_error: RwLock::new(None),
            foreground_app: RwLock::new(None),
            recent_apps: RwLock::new(Vec::new()),
            osu_running: RwLock::new(is_osu_process_running()),
            server_info_tx,
            link_quality_tx,
            pen_sample_tx,
        }
    }

    fn sync_effective_stylus_buttons(&self) {
        let fg = self.foreground_app.read().clone();
        let resolved = self.profiles.resolve_stylus_buttons(
            fg.as_ref().map(|f| f.process_name.as_str()),
            fg.as_ref().map(|f| f.window_title.as_str()),
        );
        self.injector.set_stylus_button_actions(resolved);
    }

    pub fn on_foreground_app_changed(&self, info: ForegroundAppInfo) {
        if is_osu_process_name(&info.process_name) {
            let mut running = self.osu_running.write();
            if !*running {
                *running = true;
                tracing::info!(process = %info.process_name, "osu: detected via foreground window");
            }
        }
        *self.foreground_app.write() = Some(info.clone());
        {
            let mut recent = self.recent_apps.write();
            recent.retain(|e| !e.process_name.eq_ignore_ascii_case(&info.process_name));
            recent.insert(0, info);
            recent.truncate(15);
        }
        self.sync_effective_stylus_buttons();
        self.broadcast_server_info();
    }

    /// Poll whether `osu!.exe` / `osu.exe` is currently running; broadcasts immediately on launch/exit.
    pub fn refresh_osu_running(&self) -> bool {
        let now_running = is_osu_process_running();
        let prev = {
            let mut guard = self.osu_running.write();
            let old = *guard;
            *guard = now_running;
            old
        };
        if prev != now_running {
            tracing::info!(osu_running = now_running, "osu: process state changed");
            if !now_running {
                // If osu! exited directly back to Desktop (whose shell class is ignored by window_watch),
                // clear stale foreground_app so shortcuts & stylus bindings restore cleanly too.
                let was_osu_fg = self
                    .foreground_app
                    .read()
                    .as_ref()
                    .map(|f| is_osu_process_name(&f.process_name))
                    .unwrap_or(false);
                if was_osu_fg {
                    *self.foreground_app.write() = None;
                    self.sync_effective_stylus_buttons();
                }
            }
            self.broadcast_server_info();
            return true;
        }
        false
    }

    pub fn upsert_app_profile(&self, profile: AppShortcutProfile) -> Result<(), String> {
        self.profiles.upsert(profile).map_err(|e| e.to_string())?;
        self.sync_effective_stylus_buttons();
        self.broadcast_server_info();
        Ok(())
    }

    pub fn delete_app_profile(&self, id: &str) -> Result<(), String> {
        self.profiles.delete(id).map_err(|e| e.to_string())?;
        self.sync_effective_stylus_buttons();
        self.broadcast_server_info();
        Ok(())
    }

    pub fn reset_default_profiles(&self) -> Result<(), String> {
        self.profiles.reset_templates().map_err(|e| e.to_string())?;
        self.sync_effective_stylus_buttons();
        self.broadcast_server_info();
        Ok(())
    }

    pub fn set_global_stylus_buttons(
        &self,
        buttons: HashMap<String, StylusButtonAction>,
    ) -> Result<(), String> {
        self.profiles
            .set_global_stylus_buttons(buttons)
            .map_err(|e| e.to_string())?;
        self.sync_effective_stylus_buttons();
        Ok(())
    }

    pub fn set_handwriting_config(&self, config: HandwritingConfig) -> Result<HandwritingConfig, String> {
        let saved = self
            .profiles
            .set_handwriting_config(config)
            .map_err(|e| e.to_string())?;
        if let Some(watcher) = self.handwriting_watcher.read().as_ref() {
            watcher.set_enabled(saved.enabled);
        }
        Ok(saved)
    }

    pub fn set_handwriting_watcher(&self, watcher: Arc<HandwritingWatcher>) {
        let connected = self.connected_client.read().is_some();
        watcher.set_tablet_connected(connected);
        let tap_watcher = watcher.clone();
        self.injector
            .set_stylus_tap_listener(Arc::new(move |x_px, y_px, is_down| {
                tap_watcher.notify_stylus_tap(x_px, y_px, is_down);
            }));
        *self.handwriting_watcher.write() = Some(watcher);
    }

    pub fn on_tablet_connected_changed(&self, connected: bool) {
        if let Some(watcher) = self.handwriting_watcher.read().as_ref() {
            watcher.set_tablet_connected(connected);
        }
    }

    pub fn refresh_monitors(&self) -> Vec<MonitorDescriptor> {
        let list = enumerate_monitors();
        *self.monitors.write() = list.clone();
        let selected = *self.selected_monitor_index.read();
        self.injector.update_monitors(list.clone(), selected);
        self.broadcast_server_info();
        list
    }

    pub fn set_selected_monitor(&self, idx: i32) {
        *self.selected_monitor_index.write() = idx;
        let monitors = self.monitors.read().clone();
        self.injector.update_monitors(monitors, idx);
        self.broadcast_server_info();
    }

    pub fn set_pen_backend(&self, backend: &str) -> Result<(), String> {
        self.injector.set_backend(backend)?;
        self.broadcast_server_info();
        Ok(())
    }

    pub fn set_pressure_sensitivity(&self, sensitivity: f32) {
        let clamped = sensitivity.clamp(0.5, 3.0);
        *self.pressure_sensitivity.write() = clamped;
        self.injector.set_pressure_sensitivity(clamped);
    }

    pub fn build_server_info_proto(&self) -> ServerInfo {
        let monitors = self
            .monitors
            .read()
            .iter()
            .map(|m| MonitorInfo {
                index: m.index,
                name: m.name.clone(),
                x: m.x,
                y: m.y,
                width: m.width,
                height: m.height,
                rotation_degrees: m.rotation_degrees,
                is_primary: m.is_primary,
                scale_factor: m.scale_factor,
            })
            .collect();

        let caps = self.injector.capabilities();
        let active_pen_backend = if caps.active_backend == "vmulti" {
            PenBackend::Vmulti as i32
        } else {
            PenBackend::Synthetic as i32
        };

        let fg_snapshot = self.foreground_app.read().clone();
        let matched = fg_snapshot
            .as_ref()
            .and_then(|fg| self.profiles.match_app(&fg.process_name, &fg.window_title));

        let foreground_app = fg_snapshot.map(|fg| ForegroundApp {
            process_name: fg.process_name,
            window_title: fg.window_title,
            profile_id: matched.as_ref().map(|p| p.id.clone()).unwrap_or_default(),
            profile_name: matched.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
        });

        let active_shortcuts = matched
            .map(|p| {
                p.shortcuts
                    .into_iter()
                    .map(|s| ShortcutSpec {
                        id: s.id,
                        label: s.label,
                        modifiers: s.modifiers,
                        hid_key_codes: s.hid_key_codes,
                        hold_mode: s.hold_mode,
                    })
                    .collect()
            })
            .unwrap_or_default();

        ServerInfo {
            server_id: self.security.server_id(),
            server_name: self.server_name.clone(),
            os: OperatingSystem::OsWindows as i32,
            monitors,
            selected_monitor_index: *self.selected_monitor_index.read(),
            active_pen_backend,
            synthetic_pen_available: caps.synthetic_available,
            subpixel_pen_available: caps.subpixel_available,
            vmulti_available: caps.vmulti_available,
            foreground_app,
            active_shortcuts,
            osu_running: *self.osu_running.read(),
        }
    }

    pub fn broadcast_server_info(&self) {
        let _ = self.server_info_tx.send(self.build_server_info_proto());
    }

    pub fn status_dto(&self) -> ServerStatusDto {
        let caps = self.injector.capabilities();
        let transport = self
            .connected_client
            .read()
            .as_ref()
            .map(|c| c.transport_mode.clone())
            .unwrap_or_else(|| "wifi".into());
        let (_, link_metrics) = self.metrics.snapshot(&transport);

        let foreground_app = self.foreground_app.read().clone();
        let matched = foreground_app
            .as_ref()
            .and_then(|fg| self.profiles.match_app(&fg.process_name, &fg.window_title));

        ServerStatusDto {
            server_id: self.security.server_id(),
            server_name: self.server_name.clone(),
            cert_fingerprint: self.security.cert_fingerprint(),
            lan_ips: self.lan_ips.read().iter().map(|ip| ip.to_string()).collect(),
            lan_port: LAN_PORT,
            usb_port: USB_LOOPBACK_PORT,
            monitors: self.monitors.read().clone(),
            selected_monitor_index: *self.selected_monitor_index.read(),
            active_pen_backend: caps.active_backend,
            synthetic_pen_available: caps.synthetic_available,
            subpixel_pen_available: caps.subpixel_available,
            vmulti_available: caps.vmulti_available,
            pressure_sensitivity: *self.pressure_sensitivity.read(),
            connected_client: self.connected_client.read().clone(),
            paired_devices: self.security.paired_devices(),
            link_metrics,
            server_running: *self.server_running.read(),
            server_error: self.server_error.read().clone(),
            foreground_app,
            active_profile_id: matched.as_ref().map(|p| p.id.clone()),
            active_profile_name: matched.as_ref().map(|p| p.name.clone()),
            recent_apps: self.recent_apps.read().clone(),
            app_profiles: self.profiles.list(),
            global_stylus_buttons: self.profiles.global_stylus_buttons(),
            handwriting_config: self.profiles.handwriting_config(),
            installed_recognizers: self.installed_recognizers.clone(),
            osu_running: *self.osu_running.read(),
        }
    }
}
