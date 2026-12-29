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

export interface ForegroundAppInfo {
  process_name: string;
  executable_path: string;
  window_title: string;
  pid: number;
  changed_at_ms: number;
}

export interface ShortcutKeySpec {
  id: string;
  label: string;
  modifiers: number; // bit0=Ctrl, bit1=Shift, bit2=Alt, bit3=Win
  hid_key_codes: number[];
  hold_mode: boolean;
}

export type StylusButtonSlot =
  | "primary_button"
  | "secondary_button"
  | "tail_eraser"
  | "double_tap"
  | "pinch"
  | "slide_up"
  | "slide_down";

export type StylusButtonAction =
  | { kind: "general_shortcut"; shortcut_id: string }
  | { kind: "app_shortcut"; shortcut_id: string }
  | {
      kind: "shortcut";
      modifiers: number;
      hid_key_codes: number[];
      hold_mode: boolean;
    }
  | { kind: "mouse_button"; button: number }
  | { kind: "disabled" };

export interface AppShortcutProfile {
  id: string;
  name: string;
  process_names: string[];
  title_contains: string | null;
  enabled: boolean;
  is_template: boolean;
  shortcuts: ShortcutKeySpec[];
  stylus_buttons: Record<string, StylusButtonAction>;
}

export interface HandwritingConfig {
  enabled: boolean;
  auto_commit_ms: number;
  recognizer_name: string;
}

export interface RecognizerInfoDto {
  name: string;
  short_label: string;
}

export interface RecognitionResultDto {
  candidates: string[];
  recognizer_name: string;
}

export interface HandwritingOpenedPayload {
  is_password: boolean;
  auto_commit_ms: number;
  recognizer_name: string;
  installed_recognizers: RecognizerInfoDto[];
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
  foreground_app: ForegroundAppInfo | null;
  active_profile_id: string | null;
  active_profile_name: string | null;
  recent_apps: ForegroundAppInfo[];
  app_profiles: AppShortcutProfile[];
  global_stylus_buttons: Record<string, StylusButtonAction>;
  handwriting_config: HandwritingConfig;
  installed_recognizers: RecognizerInfoDto[];
  osu_running: boolean;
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
