export interface MonitorDescriptor {
  index: number;
  name: string;
  x: number;
  y: number;
  width: number;
  height: number;
  rotation_degrees: number;
  is_primary: boolean;
  scale_factor: number;
}

export interface ConnectedClient {
  client_id: string;
  client_name: string;
  transport_mode: string;
  peer_addr: string;
}

export interface PairedDevice {
  client_id: string;
  client_name: string;
  shared_secret: string;
  paired_at_unix: number;
  last_connected_unix: number;
}

export interface LinkMetricsSnapshot {
  grade: string;
  age_p50_ms: number;
  age_p95_ms: number;
  stalls_in_window: number;
  longest_stall_ms: number;
  effective_hz: number;
  diagnosis: string;
  total_events: number;
}

export interface ServerStatusDto {
  server_id: string;
  server_name: string;
  cert_fingerprint: string;
  lan_ips: string[];
  lan_port: number;
  usb_port: number;
  monitors: MonitorDescriptor[];
  selected_monitor_index: number;
  active_pen_backend: string;
  synthetic_pen_available: boolean;
  subpixel_pen_available: boolean;
  vmulti_available: boolean;
  pressure_sensitivity: number;
  connected_client: ConnectedClient | null;
  paired_devices: PairedDevice[];
  link_metrics: LinkMetricsSnapshot;
  server_running: boolean;
  server_error: string | null;
}

export interface PairingPayloadDto {
  pair_url: string;
  short_code: string;
  expires_at_unix: number;
  cert_fingerprint: string;
  lan_ips: string[];
  lan_port: number;
}

export interface AdbDeviceInfo {
  serial: string;
  state: string;
  model: string;
  reverse_active: boolean;
}

export interface AdbOverview {
  adb_available: boolean;
  adb_path: string | null;
  devices: AdbDeviceInfo[];
  active_serial: string | null;
  diagnostic: string;
}

export interface PenSampleEvent {
  x: number;
  y: number;
  pressure: number;
  tilt_x: number;
  tilt_y: number;
  tip_down: boolean;
  in_range: boolean;
  barrel: boolean;
  eraser: boolean;
  mode: string;
}
