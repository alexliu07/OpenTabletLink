# OpenTabletLink

Cross-platform virtual graphics tablet, trackpad, shortcut deck, and osu! Raw Input absolute pointer system.

## Architecture

- **`proto/vt_protocol.proto`** — Shared Protobuf / gRPC contract (9 RPCs: `Pair`, `Handshake`, `ObserveServerInfo`, `ObserveLinkQuality`, `StreamPenEvents`, `StreamAbsoluteMouseEvents`, `StreamMouseEvents`, `StreamTouchEvents`, `StreamKeyboardEvents`).
- **`pc-server/`** — Windows server built with **Tauri v2** (React + TypeScript + Tailwind UI) and a pure **Rust** core:
  - Dual-port gRPC server (`0.0.0.0:57111` TLS + HMAC-SHA256 for Wi-Fi, `127.0.0.1:57112` loopback for USB `adb reverse`).
  - Self-signed X.509 certificate with SHA-256 fingerprint pinning in pairing QR codes.
  - LAN mDNS discovery (`_virtualtablet._tcp.local.`).
  - Three Windows injection backends:
    1. `SyntheticPenClient` (Win10 1809+ driverless `PT_PEN` with `CreateSyntheticPointerDevice2` sub-pixel HIMETRIC precision + idle `PT_TOUCH`).
    2. `SendInputClient` (Win32 `SendInput` for osu! Gaming Mode 1:1 absolute mouse, relative mouse/wheel, and HID 6KRO keyboard shortcuts).
    3. `VhidClient` (optional kernel HID driver adapter for installed `vmulti.sys` `UsagePage 0xFF00` -> `Report ID 0x05`).
- **`android-tablet/`** — Android client built with **Kotlin + Jetpack Compose + Material Design 3 Expressive**:
  - Native `MainActivity.dispatchTouchEvent` `MotionEvent` history unbatching (up to 240 Hz) and S Pen `0xd4`/`0xd5` action normalization.
  - Physical millimeter area mapping via `DisplayMetrics` (`xdpi`/`ydpi`) for **osu! Expert Mode** + **Gaming Mode (Raw Input)**.
  - Active Stylus (pressure curve, tilt, hover, barrel button), Simulated Hover, Passive Stylus Draw/Hover Clutch, Canvas Overlay fadeout trails, customizable 16-key 6KRO shortcut sets, and Drawing Focus Mode.
