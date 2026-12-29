//! Event-driven Windows foreground window listener.
//!
//! Uses `SetWinEventHook(EVENT_SYSTEM_FOREGROUND | EVENT_OBJECT_NAMECHANGE)` on a dedicated
//! Win32 message-loop thread (zero polling overhead, out-of-context hook without DLL injection).
//! Automatically unwraps UWP `ApplicationFrameHost.exe` child windows to identify the real app
//! process and filters out transient shell surfaces (taskbar, Alt+Tab, Start menu, self).

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ForegroundAppInfo {
    pub process_name: String,    // Lowercase exe filename, e.g. "photoshop.exe"
    pub executable_path: String, // Full filesystem path when accessible
    pub window_title: String,
    pub pid: u32,
    pub changed_at_ms: u64,
}

pub fn is_osu_process_name(name: &str) -> bool {
    let clean = name.trim();
    clean.eq_ignore_ascii_case("osu!.exe") || clean.eq_ignore_ascii_case("osu.exe")
}

#[cfg(windows)]
pub fn is_osu_process_running() -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = false;
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let nul = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                if is_osu_process_name(&exe) {
                    found = true;
                    break;
                }
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        found
    }
}

#[cfg(not(windows))]
pub fn is_osu_process_running() -> bool {
    false
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(windows)]
mod imp {
    use super::{now_unix_ms, ForegroundAppInfo};
    use std::cell::RefCell;
    use std::path::Path;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, BOOL, HMODULE, HWND, LPARAM, WPARAM,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, EnumChildWindows, GetClassNameW, GetForegroundWindow, GetMessageW,
        GetWindowTextW, GetWindowThreadProcessId, PostThreadMessageW, TranslateMessage,
        EVENT_OBJECT_NAMECHANGE, EVENT_SYSTEM_FOREGROUND, MSG, OBJID_WINDOW,
        WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_QUIT,
    };

    type OnForegroundCallback = Arc<dyn Fn(ForegroundAppInfo) + Send + Sync + 'static>;

    struct ThreadHookState {
        callback: OnForegroundCallback,
        last_emitted: Option<(String, String)>, // (process_name, window_title)
        self_pid: u32,
    }

    thread_local! {
        static HOOK_STATE: RefCell<Option<ThreadHookState>> = const { RefCell::new(None) };
    }

    const IGNORED_CLASSES: &[&str] = &[
        "shell_traywnd",
        "shell_secondarytraywnd",
        "notifyiconoverflowwindow",
        "taskswitchingwnd",
        "multitaskingviewframe",
        "xamlwindow",
        "progman",
        "workerw",
        "windows.ui.input.inputsite.windowclass",
    ];

    const IGNORED_PROCESSES: &[&str] = &[
        "searchhost.exe",
        "searchapp.exe",
        "startmenuexperiencehost.exe",
        "shellexperiencehost.exe",
        "textinputhost.exe",
        "lockapp.exe",
        "applicationframehost.exe",
        "open-tablet-link-server.exe",
    ];

    pub struct ForegroundWindowWatcher {
        thread_id: Arc<AtomicU32>,
        join: Option<JoinHandle<()>>,
    }

    impl ForegroundWindowWatcher {
        pub fn start<F>(on_change: F) -> Self
        where
            F: Fn(ForegroundAppInfo) + Send + Sync + 'static,
        {
            let cb: OnForegroundCallback = Arc::new(on_change);
            let thread_id = Arc::new(AtomicU32::new(0));
            let tid_clone = thread_id.clone();

            let join = thread::Builder::new()
                .name("otl-window-watch".into())
                .spawn(move || unsafe {
                    let tid = GetCurrentThreadId();
                    tid_clone.store(tid, Ordering::SeqCst);

                    let self_pid = GetCurrentProcessId();
                    HOOK_STATE.with(|slot| {
                        *slot.borrow_mut() = Some(ThreadHookState {
                            callback: cb,
                            last_emitted: None,
                            self_pid,
                        });
                    });

                    // Snapshot the current foreground window immediately on startup
                    let initial = GetForegroundWindow();
                    if !initial.0.is_null() {
                        inspect_and_emit(initial);
                    }

                    let hook_fg = SetWinEventHook(
                        EVENT_SYSTEM_FOREGROUND,
                        EVENT_SYSTEM_FOREGROUND,
                        HMODULE::default(),
                        Some(win_event_proc),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    );

                    let hook_title = SetWinEventHook(
                        EVENT_OBJECT_NAMECHANGE,
                        EVENT_OBJECT_NAMECHANGE,
                        HMODULE::default(),
                        Some(win_event_proc),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    );

                    if hook_fg.is_invalid() {
                        tracing::warn!("window_watch: SetWinEventHook(EVENT_SYSTEM_FOREGROUND) failed");
                    } else {
                        tracing::info!("window_watch: foreground window listener started");
                    }

                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }

                    if !hook_fg.is_invalid() {
                        let _ = UnhookWinEvent(hook_fg);
                    }
                    if !hook_title.is_invalid() {
                        let _ = UnhookWinEvent(hook_title);
                    }

                    HOOK_STATE.with(|slot| {
                        *slot.borrow_mut() = None;
                    });
                })
                .ok();

            Self { thread_id, join }
        }
    }

    impl Drop for ForegroundWindowWatcher {
        fn drop(&mut self) {
            let tid = self.thread_id.load(Ordering::SeqCst);
            if tid != 0 {
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
        }
    }

    unsafe extern "system" fn win_event_proc(
        _hook: HWINEVENTHOOK,
        event: u32,
        hwnd: HWND,
        id_object: i32,
        id_child: i32,
        _id_event_thread: u32,
        _dwms_event_time: u32,
    ) {
        if hwnd.0.is_null() {
            return;
        }
        if event == EVENT_OBJECT_NAMECHANGE {
            // Only care about title changes of the top-level active foreground window itself
            if id_object != OBJID_WINDOW.0 || id_child != 0 {
                return;
            }
            if hwnd != GetForegroundWindow() {
                return;
            }
        }
        inspect_and_emit(hwnd);
    }

    unsafe fn inspect_and_emit(hwnd: HWND) {
        let class_name = read_class_name(hwnd).to_ascii_lowercase();
        if IGNORED_CLASSES.iter().any(|&c| c == class_name) {
            return;
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return;
        }

        let self_pid = HOOK_STATE.with(|slot| slot.borrow().as_ref().map(|s| s.self_pid).unwrap_or(0));
        if pid == self_pid {
            return;
        }

        let (mut process_name, mut executable_path) = match query_process_image(pid) {
            Some(pair) => pair,
            None => return,
        };

        // Unwrap UWP / Microsoft Store apps hosted inside ApplicationFrameHost.exe
        if process_name == "applicationframehost.exe" {
            if let Some(uwp_pid) = find_uwp_child_pid(hwnd, pid) {
                if let Some((real_name, real_path)) = query_process_image(uwp_pid) {
                    pid = uwp_pid;
                    process_name = real_name;
                    executable_path = real_path;
                }
            }
        }

        if IGNORED_PROCESSES.iter().any(|&p| p == process_name) {
            return;
        }

        let window_title = read_window_title(hwnd);
        if window_title.is_empty() && process_name == "explorer.exe" {
            return;
        }

        let info = ForegroundAppInfo {
            process_name: process_name.clone(),
            executable_path,
            window_title: window_title.clone(),
            pid,
            changed_at_ms: now_unix_ms(),
        };

        HOOK_STATE.with(|slot| {
            let mut guard = slot.borrow_mut();
            if let Some(state) = guard.as_mut() {
                let key = (process_name, window_title);
                if state.last_emitted.as_ref() == Some(&key) {
                    return;
                }
                state.last_emitted = Some(key);
                (state.callback)(info);
            }
        });
    }

    unsafe fn read_window_title(hwnd: HWND) -> String {
        let mut buf = [0u16; 512];
        let len = GetWindowTextW(hwnd, &mut buf);
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize]).trim().to_string()
    }

    unsafe fn read_class_name(hwnd: HWND) -> String {
        let mut buf = [0u16; 128];
        let len = GetClassNameW(hwnd, &mut buf);
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }

    unsafe fn query_process_image(pid: u32) -> Option<(String, String)> {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full_path = String::from_utf16_lossy(&buf[..len as usize]);
        let exe_name = Path::new(&full_path)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())?;
        Some((exe_name, full_path))
    }

    struct UwpSearchCtx {
        host_pid: u32,
        found_pid: u32,
    }

    unsafe fn find_uwp_child_pid(parent: HWND, host_pid: u32) -> Option<u32> {
        unsafe extern "system" fn enum_child(child: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut UwpSearchCtx);
            let mut child_pid = 0u32;
            GetWindowThreadProcessId(child, Some(&mut child_pid));
            if child_pid != 0 && child_pid != ctx.host_pid {
                ctx.found_pid = child_pid;
                return BOOL(0); // Stop enumeration
            }
            BOOL(1)
        }

        let mut ctx = UwpSearchCtx {
            host_pid,
            found_pid: 0,
        };
        let ptr = &mut ctx as *mut UwpSearchCtx as isize;
        let _ = EnumChildWindows(parent, Some(enum_child), LPARAM(ptr));
        if ctx.found_pid != 0 {
            Some(ctx.found_pid)
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::ForegroundAppInfo;

    pub struct ForegroundWindowWatcher;
    impl ForegroundWindowWatcher {
        pub fn start<F>(_on_change: F) -> Self
        where
            F: Fn(ForegroundAppInfo) + Send + Sync + 'static,
        {
            Self
        }
    }
}

pub use imp::ForegroundWindowWatcher;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_osu_stable_and_lazer_process_names() {
        assert!(is_osu_process_name("osu!.exe"));
        assert!(is_osu_process_name("OSU!.EXE"));
        assert!(is_osu_process_name("osu.exe"));
        assert!(!is_osu_process_name("osui.exe"));
        assert!(!is_osu_process_name("chrome.exe"));
    }
}
