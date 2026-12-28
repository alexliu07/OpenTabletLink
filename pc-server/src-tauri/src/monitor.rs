use serde::Serialize;

/// Enable Per-Monitor DPI Awareness V2 before any Win32 display/cursor/pointer APIs run.
/// Without this, `GetMonitorInfoW` returns DPI-virtualized logical coordinates (e.g. 1707x1067
/// on a 2560x1600 display at 150% scaling) instead of true physical pixels.
#[cfg(windows)]
pub fn enable_per_monitor_dpi_awareness() {
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwareness, SetProcessDpiAwarenessContext,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, PROCESS_PER_MONITOR_DPI_AWARE,
    };
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_err() {
            let _ = SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE);
        }
    }
}

#[cfg(not(windows))]
pub fn enable_per_monitor_dpi_awareness() {}

#[derive(Debug, Clone, Serialize)]
pub struct MonitorDescriptor {
    pub index: u32,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub rotation_degrees: u32,
    pub is_primary: bool,
    pub scale_factor: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct RectPx {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl RectPx {
    pub fn union_all(monitors: &[MonitorDescriptor]) -> Self {
        if monitors.is_empty() {
            return Self {
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
            };
        }
        let min_x = monitors.iter().map(|m| m.x).min().unwrap_or(0);
        let min_y = monitors.iter().map(|m| m.y).min().unwrap_or(0);
        let max_x = monitors
            .iter()
            .map(|m| m.x + m.width)
            .max()
            .unwrap_or(1920);
        let max_y = monitors
            .iter()
            .map(|m| m.y + m.height)
            .max()
            .unwrap_or(1080);
        Self {
            left: min_x,
            top: min_y,
            width: (max_x - min_x).max(1),
            height: (max_y - min_y).max(1),
        }
    }
}

#[cfg(windows)]
pub fn virtual_desktop_bounds() -> RectPx {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };
    unsafe {
        let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
        RectPx {
            left,
            top,
            width,
            height,
        }
    }
}

#[cfg(not(windows))]
pub fn virtual_desktop_bounds() -> RectPx {
    RectPx {
        left: 0,
        top: 0,
        width: 1920,
        height: 1080,
    }
}

#[cfg(windows)]
pub fn enumerate_monitors() -> Vec<MonitorDescriptor> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, DEVMODEW,
        ENUM_CURRENT_SETTINGS, HDC, HMONITOR, MONITORINFOEXW,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

    unsafe extern "system" fn enum_proc(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let list = &mut *(lparam.0 as *mut Vec<MonitorDescriptor>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;

        if GetMonitorInfoW(hmonitor, &mut info.monitorInfo as *mut _).as_bool() {
            let r = info.monitorInfo.rcMonitor;
            let raw_name = &info.szDevice;
            let nul = raw_name.iter().position(|&c| c == 0).unwrap_or(raw_name.len());
            let device_name = String::from_utf16_lossy(&raw_name[..nul]);

            // Query current rotation via EnumDisplaySettingsW
            let mut devmode = DEVMODEW::default();
            devmode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
            let rotation = if EnumDisplaySettingsW(
                PCWSTR(raw_name.as_ptr()),
                ENUM_CURRENT_SETTINGS,
                &mut devmode,
            )
            .as_bool()
            {
                match devmode.Anonymous1.Anonymous2.dmDisplayOrientation.0 {
                    1 => 90,
                    2 => 180,
                    3 => 270,
                    _ => 0,
                }
            } else {
                0
            };

            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let scale_factor = if GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() {
                (dpi_x as f32) / 96.0
            } else {
                1.0
            };

            let idx = list.len() as u32;
            let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
            list.push(MonitorDescriptor {
                index: idx,
                name: format!("Display {} ({})", idx + 1, device_name.trim_start_matches(r"\\.\")),
                x: r.left,
                y: r.top,
                width: (r.right - r.left).max(1),
                height: (r.bottom - r.top).max(1),
                rotation_degrees: rotation,
                is_primary,
                scale_factor,
            });
        }
        BOOL(1)
    }

    let mut monitors: Vec<MonitorDescriptor> = Vec::new();
    unsafe {
        let ptr = &mut monitors as *mut Vec<MonitorDescriptor> as isize;
        let _ = EnumDisplayMonitors(HDC::default(), None, Some(enum_proc), LPARAM(ptr));
    }

    if monitors.is_empty() {
        monitors.push(MonitorDescriptor {
            index: 0,
            name: "Primary Display".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            rotation_degrees: 0,
            is_primary: true,
            scale_factor: 1.0,
        });
    }
    monitors
}

#[cfg(not(windows))]
pub fn enumerate_monitors() -> Vec<MonitorDescriptor> {
    vec![MonitorDescriptor {
        index: 0,
        name: "Primary Display".into(),
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
        rotation_degrees: 0,
        is_primary: true,
        scale_factor: 1.0,
    }]
}
