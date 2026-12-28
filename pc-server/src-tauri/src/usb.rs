use serde::Serialize;
use std::path::PathBuf;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize)]
pub struct AdbDeviceInfo {
    pub serial: String,
    pub state: String, // "device", "unauthorized", "offline"
    pub model: String,
    pub reverse_active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdbOverview {
    pub adb_available: bool,
    pub adb_path: Option<String>,
    pub devices: Vec<AdbDeviceInfo>,
    pub active_serial: Option<String>,
    pub diagnostic: String,
}

pub fn find_adb_binary() -> Option<PathBuf> {
    // 1. Next to our executable (adb/adb.exe)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let bundled = dir.join("adb").join(adb_name());
            if bundled.exists() {
                return Some(bundled);
            }
        }
    }
    // 2. ANDROID_HOME / ANDROID_SDK_ROOT
    for env_var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(root) = std::env::var(env_var) {
            let p = PathBuf::from(root).join("platform-tools").join(adb_name());
            if p.exists() {
                return Some(p);
            }
        }
    }
    // 3. Default Windows Android SDK location
    if let Some(local_app) = dirs::data_local_dir() {
        let p = local_app
            .join("Android")
            .join("Sdk")
            .join("platform-tools")
            .join(adb_name());
        if p.exists() {
            return Some(p);
        }
    }
    // 4. Fallback to system PATH
    let probe = run_cmd(PathBuf::from(adb_name()), &["version"]).ok()?;
    if probe.status.success() {
        return Some(PathBuf::from(adb_name()));
    }
    None
}

fn adb_name() -> &'static str {
    if cfg!(windows) {
        "adb.exe"
    } else {
        "adb"
    }
}

fn run_cmd(bin: PathBuf, args: &[&str]) -> std::io::Result<std::process::Output> {
    let mut cmd = Command::new(bin);
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.output()
}

pub fn list_adb_devices(usb_port: u16) -> AdbOverview {
    let Some(adb) = find_adb_binary() else {
        return AdbOverview {
            adb_available: false,
            adb_path: None,
            devices: vec![],
            active_serial: None,
            diagnostic: "adb not found. Install Android Platform-Tools or place adb.exe in ./adb/".into(),
        };
    };

    let output = match run_cmd(adb.clone(), &["devices", "-l"]) {
        Ok(o) => o,
        Err(e) => {
            return AdbOverview {
                adb_available: true,
                adb_path: Some(adb.display().to_string()),
                devices: vec![],
                active_serial: None,
                diagnostic: format!("Failed to invoke adb: {e}"),
            };
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut devices = Vec::new();
    for line in stdout.lines().skip(1) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(serial) = parts.next() else { continue };
        let Some(state) = parts.next() else { continue };

        let mut model = serial.to_string();
        for tok in parts {
            if let Some(m) = tok.strip_prefix("model:") {
                model = m.replace('_', " ");
            }
        }

        let reverse_active = if state == "device" {
            is_reverse_active(&adb, serial, usb_port)
        } else {
            false
        };

        devices.push(AdbDeviceInfo {
            serial: serial.to_string(),
            state: state.to_string(),
            model,
            reverse_active,
        });
    }

    let diagnostic = if devices.is_empty() {
        "No Android USB device detected. Connect cable and enable USB Debugging.".into()
    } else if devices.iter().any(|d| d.state == "unauthorized") {
        "Android device connected, awaiting 'Allow USB debugging' confirmation on tablet.".into()
    } else if devices.iter().any(|d| d.reverse_active) {
        format!("USB ADB reverse tunnel active on tcp:{usb_port}.")
    } else {
        "Android device ready. Click Connect USB to establish adb reverse tunnel.".into()
    };

    let active_serial = devices
        .iter()
        .find(|d| d.reverse_active)
        .map(|d| d.serial.clone());

    AdbOverview {
        adb_available: true,
        adb_path: Some(adb.display().to_string()),
        devices,
        active_serial,
        diagnostic,
    }
}

fn is_reverse_active(adb: &PathBuf, serial: &str, port: u16) -> bool {
    let needle = format!("tcp:{port}");
    match run_cmd(adb.clone(), &["-s", serial, "reverse", "--list"]) {
        Ok(o) if o.status.success() => {
            String::from_utf8_lossy(&o.stdout).contains(&needle)
        }
        _ => false,
    }
}

pub fn setup_adb_reverse(serial: &str, port: u16) -> Result<String, String> {
    let adb = find_adb_binary().ok_or_else(|| "adb binary not found".to_string())?;
    let spec = format!("tcp:{port}");
    let out = run_cmd(adb, &["-s", serial, "reverse", &spec, &spec])
        .map_err(|e| format!("Failed to run adb reverse: {e}"))?;
    if out.status.success() {
        tracing::info!(serial = %serial, port = port, "usb: adb reverse established");
        Ok(format!("ADB reverse established: {serial} -> 127.0.0.1:{port}"))
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(format!("adb reverse failed: {stderr}"))
    }
}

pub fn kill_adb_server() -> Result<(), String> {
    let adb = find_adb_binary().ok_or_else(|| "adb binary not found".to_string())?;
    let _ = run_cmd(adb, &["kill-server"]).map_err(|e| e.to_string())?;
    Ok(())
}
