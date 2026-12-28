use crate::inject::InputInjector;
use crate::metrics::{LinkMetricsSnapshot, LinkStallMeter};
use crate::monitor::{enumerate_monitors, MonitorDescriptor};
use crate::proto::otl::{LinkQuality, MonitorInfo, OperatingSystem, PenBackend, ServerInfo};
use crate::security::{PairedDevice, SecurityManager};
use parking_lot::RwLock;
use serde::Serialize;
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
}

pub struct ServerState {
    pub server_name: String,
    pub lan_ips: RwLock<Vec<IpAddr>>,
    pub security: Arc<SecurityManager>,
    pub injector: Arc<InputInjector>,
    pub metrics: Arc<LinkStallMeter>,
    pub monitors: RwLock<Vec<MonitorDescriptor>>,
    pub selected_monitor_index: RwLock<i32>,
    pub pressure_sensitivity: RwLock<f32>,
    pub connected_client: RwLock<Option<ConnectedClient>>,
    pub server_running: RwLock<bool>,
    pub server_error: RwLock<Option<String>>,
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
        let (server_info_tx, _) = broadcast::channel(32);
        let (link_quality_tx, _) = broadcast::channel(32);
        let (pen_sample_tx, _) = broadcast::channel(256);

        Self {
            server_name,
            lan_ips: RwLock::new(lan_ips),
            security,
            injector,
            metrics: Arc::new(LinkStallMeter::new()),
            monitors: RwLock::new(monitors),
            selected_monitor_index: RwLock::new(primary_idx),
            pressure_sensitivity: RwLock::new(1.0),
            connected_client: RwLock::new(None),
            server_running: RwLock::new(false),
            server_error: RwLock::new(None),
            server_info_tx,
            link_quality_tx,
            pen_sample_tx,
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
        }
    }
}
