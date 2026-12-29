//! UI Automation (UIA) input-box detector + non-activating Win32 overlay helpers.
//!
//! Runs on a dedicated MTA worker thread so UIA COM queries never block the 240Hz pen
//! injection path or Tauri's main UI loop. Automatically pops up the floating handwriting
//! pad below the focused input box (or caret) when the user taps into an editable field
//! using the tablet stylus, and hides it when focus leaves editable controls.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub enum HandwritingOverlayAction {
    Show {
        x_px: i32,
        y_px: i32,
        width_px: i32,
        height_px: i32,
        target_hwnd: isize,
        is_password: bool,
    },
    Hide,
}

#[cfg(windows)]
mod imp {
    use super::HandwritingOverlayAction;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU64, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};
    use windows::core::{implement, Interface, Result as WinResult};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, MONITORINFO,
        MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationFocusChangedEventHandler,
        IUIAutomationFocusChangedEventHandler_Impl, IUIAutomationTextPattern,
        IUIAutomationTextPattern2, IUIAutomationValuePattern, UIA_ComboBoxControlTypeId,
        UIA_CustomControlTypeId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
        UIA_GroupControlTypeId, UIA_IsReadOnlyAttributeId, UIA_PaneControlTypeId,
        UIA_TextControlTypeId, UIA_TextEditPatternId, UIA_TextPattern2Id, UIA_TextPatternId,
        UIA_ValuePatternId,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetGUIThreadInfo, GetWindowLongPtrW, GetWindowRect,
        GetWindowThreadProcessId, SetWindowLongPtrW, SetWindowPos, ShowWindow, GUITHREADINFO,
        GWL_EXSTYLE, HWND_TOPMOST, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
        SWP_SHOWWINDOW, SW_HIDE, WM_MOUSEACTIVATE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST,
    };

    const LOGICAL_PAD_WIDTH: f32 = 540.0;
    const LOGICAL_PAD_HEIGHT: f32 = 225.0;
    const STYLUS_TRIGGER_WINDOW_MS: u64 = 3000;
    const SUBCLASS_ID: usize = 0x4F54_4C48; // "OTLH"

    fn now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    #[derive(Debug, Clone, Copy)]
    enum InspectTrigger {
        FocusChanged,
        StylusTap { x_px: i32, y_px: i32 },
        Shutdown,
    }

    #[implement(IUIAutomationFocusChangedEventHandler)]
    struct FocusChangedHandler {
        tx: Sender<InspectTrigger>,
    }

    impl IUIAutomationFocusChangedEventHandler_Impl for FocusChangedHandler_Impl {
        fn HandleFocusChangedEvent(
            &self,
            _sender: Option<&IUIAutomationElement>,
        ) -> WinResult<()> {
            let _ = self.tx.send(InspectTrigger::FocusChanged);
            Ok(())
        }
    }

    pub struct HandwritingWatcher {
        tx: Sender<InspectTrigger>,
        enabled: Arc<AtomicBool>,
        tablet_connected: Arc<AtomicBool>,
        pad_visible: Arc<AtomicBool>,
        preview_mode: Arc<AtomicBool>,
        pad_hwnd: Arc<AtomicIsize>,
        target_hwnd: Arc<AtomicIsize>,
        last_stylus_tap_ms: Arc<AtomicU64>,
        last_stylus_x: Arc<AtomicI32>,
        last_stylus_y: Arc<AtomicI32>,
        join: Option<JoinHandle<()>>,
    }

    impl HandwritingWatcher {
        pub fn start<F>(initial_enabled: bool, on_action: F) -> Self
        where
            F: Fn(HandwritingOverlayAction) + Send + Sync + 'static,
        {
            let (tx, rx) = mpsc::channel::<InspectTrigger>();
            let enabled = Arc::new(AtomicBool::new(initial_enabled));
            let tablet_connected = Arc::new(AtomicBool::new(false));
            let pad_visible = Arc::new(AtomicBool::new(false));
            let preview_mode = Arc::new(AtomicBool::new(false));
            let pad_hwnd = Arc::new(AtomicIsize::new(0));
            let target_hwnd = Arc::new(AtomicIsize::new(0));
            let last_stylus_tap_ms = Arc::new(AtomicU64::new(0));
            let last_stylus_x = Arc::new(AtomicI32::new(0));
            let last_stylus_y = Arc::new(AtomicI32::new(0));

            let worker_tx = tx.clone();
            let w_enabled = enabled.clone();
            let w_connected = tablet_connected.clone();
            let w_visible = pad_visible.clone();
            let w_preview = preview_mode.clone();
            let w_pad_hwnd = pad_hwnd.clone();
            let w_target_hwnd = target_hwnd.clone();
            let w_tap_ms = last_stylus_tap_ms.clone();
            let w_tap_x = last_stylus_x.clone();
            let w_tap_y = last_stylus_y.clone();

            let join = thread::Builder::new()
                .name("otl-handwriting-uia".into())
                .spawn(move || {
                    run_uia_loop(
                        rx,
                        worker_tx,
                        w_enabled,
                        w_connected,
                        w_visible,
                        w_preview,
                        w_pad_hwnd,
                        w_target_hwnd,
                        w_tap_ms,
                        w_tap_x,
                        w_tap_y,
                        Arc::new(on_action),
                    );
                })
                .ok();

            Self {
                tx,
                enabled,
                tablet_connected,
                pad_visible,
                preview_mode,
                pad_hwnd,
                target_hwnd,
                last_stylus_tap_ms,
                last_stylus_x,
                last_stylus_y,
                join,
            }
        }

        pub fn set_enabled(&self, on: bool) {
            self.enabled.store(on, Ordering::SeqCst);
        }

        pub fn is_enabled(&self) -> bool {
            self.enabled.load(Ordering::SeqCst)
        }

        pub fn set_tablet_connected(&self, connected: bool) {
            self.tablet_connected.store(connected, Ordering::SeqCst);
        }

        pub fn set_pad_hwnd(&self, hwnd: isize) {
            self.pad_hwnd.store(hwnd, Ordering::SeqCst);
        }

        pub fn pad_hwnd(&self) -> isize {
            self.pad_hwnd.load(Ordering::SeqCst)
        }

        pub fn set_pad_visible(&self, visible: bool) {
            self.pad_visible.store(visible, Ordering::SeqCst);
            if !visible {
                self.preview_mode.store(false, Ordering::SeqCst);
            }
        }

        pub fn set_preview_mode(&self, preview: bool) {
            self.preview_mode.store(preview, Ordering::SeqCst);
        }

        pub fn target_hwnd(&self) -> isize {
            self.target_hwnd.load(Ordering::SeqCst)
        }

        pub fn set_target_hwnd(&self, hwnd: isize) {
            self.target_hwnd.store(hwnd, Ordering::SeqCst);
        }

        /// Called from `InputInjector::inject_pen` when the stylus tip touches down or lifts up.
        /// Never blocks: only updates atomics and sends a non-blocking channel message on lift.
        pub fn notify_stylus_tap(&self, x_px: i32, y_px: i32, is_down: bool) {
            if !self.enabled.load(Ordering::Relaxed) {
                return;
            }
            // Ignore taps landing inside the floating handwriting pad itself
            if self.pad_visible.load(Ordering::Relaxed)
                && unsafe { is_point_inside_hwnd(self.pad_hwnd.load(Ordering::Relaxed), x_px, y_px) }
            {
                return;
            }
            self.last_stylus_x.store(x_px, Ordering::Relaxed);
            self.last_stylus_y.store(y_px, Ordering::Relaxed);
            self.last_stylus_tap_ms.store(now_ms(), Ordering::Relaxed);

            if !is_down {
                let _ = self.tx.send(InspectTrigger::StylusTap { x_px, y_px });
            }
        }
    }

    impl Drop for HandwritingWatcher {
        fn drop(&mut self) {
            let _ = self.tx.send(InspectTrigger::Shutdown);
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_uia_loop(
        rx: Receiver<InspectTrigger>,
        tx_for_handler: Sender<InspectTrigger>,
        enabled: Arc<AtomicBool>,
        tablet_connected: Arc<AtomicBool>,
        pad_visible: Arc<AtomicBool>,
        preview_mode: Arc<AtomicBool>,
        pad_hwnd: Arc<AtomicIsize>,
        target_hwnd: Arc<AtomicIsize>,
        last_stylus_tap_ms: Arc<AtomicU64>,
        last_stylus_x: Arc<AtomicI32>,
        last_stylus_y: Arc<AtomicI32>,
        on_action: Arc<dyn Fn(HandwritingOverlayAction) + Send + Sync>,
    ) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let self_pid = GetCurrentProcessId();

            let automation: IUIAutomation =
                match CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) {
                    Ok(a) => a,
                    Err(e) => {
                        tracing::warn!("handwriting_watch: CoCreateInstance(CUIAutomation) failed: {e}");
                        return;
                    }
                };

            let handler: IUIAutomationFocusChangedEventHandler = FocusChangedHandler {
                tx: tx_for_handler,
            }
            .into();

            if let Err(e) = automation.AddFocusChangedEventHandler(None, &handler) {
                tracing::warn!("handwriting_watch: AddFocusChangedEventHandler failed: {e}");
            } else {
                tracing::info!("handwriting_watch: UIA focus listener started");
            }

            while let Ok(first) = rx.recv() {
                if matches!(first, InspectTrigger::Shutdown) {
                    break;
                }

                // Wait briefly so target apps finish applying focus & caret updates,
                // coalescing any burst of events that arrive in the same window.
                let delay = match first {
                    InspectTrigger::StylusTap { .. } => Duration::from_millis(85),
                    InspectTrigger::FocusChanged => Duration::from_millis(55),
                    InspectTrigger::Shutdown => break,
                };
                thread::sleep(delay);

                let mut trigger = first;
                let mut shutdown = false;
                while let Ok(more) = rx.try_recv() {
                    match more {
                        InspectTrigger::Shutdown => {
                            shutdown = true;
                            break;
                        }
                        InspectTrigger::StylusTap { .. } => {
                            trigger = more;
                        }
                        InspectTrigger::FocusChanged => {
                            if !matches!(trigger, InspectTrigger::StylusTap { .. }) {
                                trigger = more;
                            }
                        }
                    }
                }
                if shutdown {
                    break;
                }

                if !enabled.load(Ordering::Relaxed) {
                    if pad_visible.swap(false, Ordering::SeqCst) {
                        on_action(HandwritingOverlayAction::Hide);
                    }
                    continue;
                }

                let pad_h = pad_hwnd.load(Ordering::Relaxed);
                let fg = GetForegroundWindow();
                if fg.0.is_null() {
                    continue;
                }
                // Never hide or reposition because our own floating handwriting pad got touched
                if fg.0 as isize == pad_h {
                    continue;
                }

                let mut fg_pid = 0u32;
                let fg_tid = GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                if fg_pid == self_pid {
                    // Keep pad open when the user explicitly opened Preview mode in Settings
                    if preview_mode.load(Ordering::Relaxed) {
                        continue;
                    }
                    // Focus moved to OpenTabletLink's main settings window -> hide pad cleanly
                    if pad_visible.swap(false, Ordering::SeqCst) {
                        on_action(HandwritingOverlayAction::Hide);
                    }
                    continue;
                }
                preview_mode.store(false, Ordering::Relaxed);

                let tap_point = match trigger {
                    InspectTrigger::StylusTap { x_px, y_px } => Some((x_px, y_px)),
                    _ => None,
                };

                // Inspect focused UIA element (with ElementFromPoint + one short retry for lazy Electron/Chromium a11y trees)
                let mut inspected = inspect_focused_input(&automation, fg_pid, fg_tid, tap_point);
                if inspected.is_none() && tap_point.is_some() {
                    thread::sleep(Duration::from_millis(180));
                    inspected = inspect_focused_input(&automation, fg_pid, fg_tid, tap_point);
                }

                match inspected {
                    Some(info) => {
                        let now = now_ms();
                        let tap_age = now.saturating_sub(last_stylus_tap_ms.load(Ordering::Relaxed));
                        let stylus_triggered = matches!(trigger, InspectTrigger::StylusTap { .. })
                            || (tap_age <= STYLUS_TRIGGER_WINDOW_MS
                                && tablet_connected.load(Ordering::Relaxed));

                        if !stylus_triggered {
                            continue;
                        }

                        // If triggered purely by a StylusTap on an already-focused element, verify
                        // the tap actually landed inside the input element (or near it) so tapping
                        // outside an input box does not falsely reopen the pad.
                        if let InspectTrigger::StylusTap { x_px, y_px } = trigger {
                            if rect_valid(&info.element_rect)
                                && !rect_contains_with_margin(&info.element_rect, x_px, y_px, 24)
                            {
                                tracing::info!(
                                    tap_x = x_px,
                                    tap_y = y_px,
                                    rect_l = info.element_rect.left,
                                    rect_t = info.element_rect.top,
                                    rect_r = info.element_rect.right,
                                    rect_b = info.element_rect.bottom,
                                    "handwriting_watch: tap landed outside focused input rect -> hide"
                                );
                                if pad_visible.swap(false, Ordering::SeqCst) {
                                    on_action(HandwritingOverlayAction::Hide);
                                }
                                continue;
                            }
                        }

                        let tap_pt = (
                            last_stylus_x.load(Ordering::Relaxed),
                            last_stylus_y.load(Ordering::Relaxed),
                        );
                        let (x_px, y_px, width_px, height_px) =
                            compute_pad_placement(&info, tap_pt);

                        tracing::info!(
                            fg_pid,
                            pad_x = x_px,
                            pad_y = y_px,
                            pad_w = width_px,
                            pad_h = height_px,
                            "handwriting_watch: showing handwriting pad for editable input"
                        );
                        target_hwnd.store(fg.0 as isize, Ordering::SeqCst);
                        pad_visible.store(true, Ordering::SeqCst);
                        on_action(HandwritingOverlayAction::Show {
                            x_px,
                            y_px,
                            width_px,
                            height_px,
                            target_hwnd: fg.0 as isize,
                            is_password: info.is_password,
                        });
                    }
                    None => {
                        // Ignore noisy FocusChanged bursts right after a StylusTap opened the pad
                        let tap_age = now_ms().saturating_sub(last_stylus_tap_ms.load(Ordering::Relaxed));
                        if matches!(trigger, InspectTrigger::FocusChanged)
                            && pad_visible.load(Ordering::Relaxed)
                            && tap_age < 450
                        {
                            continue;
                        }
                        if pad_visible.swap(false, Ordering::SeqCst) {
                            on_action(HandwritingOverlayAction::Hide);
                        }
                    }
                }
            }

            let _ = automation.RemoveFocusChangedEventHandler(&handler);
        }
    }

    struct FocusedInputInfo {
        element_rect: RECT,
        caret_rect: Option<RECT>,
        is_password: bool,
    }

    unsafe fn inspect_focused_input(
        automation: &IUIAutomation,
        fg_pid: u32,
        fg_tid: u32,
        tap_point: Option<(i32, i32)>,
    ) -> Option<FocusedInputInfo> {
        let win32_caret = query_win32_caret_rect(fg_tid);
        let walker = automation.ControlViewWalker().ok();

        // 1. Primary path: inspect UIA GetFocusedElement() and walk up 0..=3 ancestors
        if let Ok(focused) = automation.GetFocusedElement() {
            let mut current = focused.clone();
            for depth in 0..=3 {
                if let Some(info) = evaluate_uia_element(&current, win32_caret, depth == 0) {
                    return Some(info);
                }
                if depth == 3 {
                    break;
                }
                let Some(ref w) = walker else {
                    break;
                };
                match w.GetParentElement(&current) {
                    Ok(parent) => current = parent,
                    Err(_) => break,
                }
            }

            if let Some((tx, ty)) = tap_point {
                let ct = focused.CurrentControlType().map(|c| c.0).unwrap_or(-1);
                let cls = focused
                    .CurrentClassName()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                let role = focused
                    .CurrentAriaRole()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                tracing::info!(
                    tap_x = tx,
                    tap_y = ty,
                    fg_pid,
                    focused_type = ct,
                    focused_cls = %cls,
                    focused_role = %role,
                    "handwriting_watch: GetFocusedElement did not match editable; trying ElementFromPoint"
                );
            }

            if win32_caret.is_some() {
                let element_rect = focused.CurrentBoundingRectangle().unwrap_or_default();
                return Some(FocusedInputInfo {
                    element_rect,
                    caret_rect: win32_caret,
                    is_password: false,
                });
            }
        } else if let Some((tx, ty)) = tap_point {
            tracing::info!(
                tap_x = tx,
                tap_y = ty,
                fg_pid,
                "handwriting_watch: GetFocusedElement failed; trying ElementFromPoint"
            );
        }

        // 2. Fallback for Electron / Chromium apps (e.g. QQNT ProseMirror) whose lazy a11y tree
        // wakes up or exposes the exact rich-text node under ElementFromPoint before GetFocusedElement.
        if let Some((tx, ty)) = tap_point {
            if let Ok(hit) = automation.ElementFromPoint(POINT { x: tx, y: ty }) {
                let mut current = hit.clone();
                for depth in 0..=4 {
                    let elem_pid = current.CurrentProcessId().unwrap_or(0) as u32;
                    if elem_pid == fg_pid || elem_pid == 0 {
                        if let Some(info) = evaluate_uia_element(&current, win32_caret, false) {
                            let ct = current.CurrentControlType().map(|c| c.0).unwrap_or(-1);
                            let cls = current
                                .CurrentClassName()
                                .map(|b| b.to_string())
                                .unwrap_or_default();
                            tracing::info!(
                                tap_x = tx,
                                tap_y = ty,
                                depth,
                                hit_type = ct,
                                hit_cls = %cls,
                                "handwriting_watch: ElementFromPoint matched editable input"
                            );
                            return Some(info);
                        }
                    }
                    if depth == 4 {
                        break;
                    }
                    let Some(ref w) = walker else {
                        break;
                    };
                    match w.GetParentElement(&current) {
                        Ok(parent) => current = parent,
                        Err(_) => break,
                    }
                }
                let ct = hit.CurrentControlType().map(|c| c.0).unwrap_or(-1);
                let cls = hit
                    .CurrentClassName()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                let role = hit
                    .CurrentAriaRole()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                tracing::info!(
                    tap_x = tx,
                    tap_y = ty,
                    fg_pid,
                    hit_type = ct,
                    hit_cls = %cls,
                    hit_role = %role,
                    "handwriting_watch: ElementFromPoint also not editable"
                );
            }
        }

        None
    }

    unsafe fn evaluate_uia_element(
        elem: &IUIAutomationElement,
        win32_caret: Option<RECT>,
        is_direct_focus: bool,
    ) -> Option<FocusedInputInfo> {
        let enabled = elem.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false);
        if !enabled {
            return None;
        }
        let focusable = elem
            .CurrentIsKeyboardFocusable()
            .map(|b| b.as_bool())
            .unwrap_or(false);
        if is_direct_focus && !focusable {
            // Still allow ancestor check (inner <p> nodes inside contenteditable may report focusable=false)
            return None;
        }

        let control_type = elem.CurrentControlType().ok()?;
        let is_password = elem
            .CurrentIsPassword()
            .map(|b| b.as_bool())
            .unwrap_or(false);

        let aria_role = elem
            .CurrentAriaRole()
            .map(|b| b.to_string().to_ascii_lowercase())
            .unwrap_or_default();
        let class_name = elem
            .CurrentClassName()
            .map(|b| b.to_string().to_ascii_lowercase())
            .unwrap_or_default();

        // Query ValuePattern read-only status when available
        let value_read_only: Option<bool> = elem
            .GetCurrentPattern(UIA_ValuePatternId)
            .ok()
            .and_then(|unk| unk.cast::<IUIAutomationValuePattern>().ok())
            .and_then(|vp| vp.CurrentIsReadOnly().ok())
            .map(|b| b.as_bool());

        let has_text_edit = elem.GetCurrentPattern(UIA_TextEditPatternId).is_ok();
        let text_read_only = query_text_pattern_read_only(elem);
        let uia_caret = query_uia_caret_rect(elem);

        let is_rich_editor_class = class_name.contains("ck-editor__editable")
            || class_name.contains("ql-editor")
            || class_name.contains("prosemirror")
            || class_name.contains("cm-content")
            || class_name.contains("editor-input");

        let is_textbox_role =
            aria_role == "textbox" || aria_role == "searchbox" || aria_role == "spinbutton";

        let explicitly_read_only = value_read_only == Some(true) || text_read_only == Some(true);

        let is_editable = if explicitly_read_only {
            false
        } else if control_type == UIA_EditControlTypeId || is_textbox_role || is_rich_editor_class {
            true
        } else if control_type == UIA_DocumentControlTypeId {
            // Distinguish editable editors (Obsidian / Word / contenteditable / Notepad)
            // from read-only web pages and PDFs.
            value_read_only == Some(false)
                || text_read_only == Some(false)
                || has_text_edit
                || win32_caret.is_some()
        } else if control_type == UIA_GroupControlTypeId
            || control_type == UIA_CustomControlTypeId
            || control_type == UIA_PaneControlTypeId
            || control_type == UIA_TextControlTypeId
        {
            // Electron/Chromium `contenteditable="true"` divs (such as QQ NT's chat box)
            // are often exposed as Group/Custom/Pane with TextEditPattern, writable TextPattern,
            // or an active UIA caret range.
            has_text_edit
                || text_read_only == Some(false)
                || value_read_only == Some(false)
                || (is_direct_focus && uia_caret.is_some())
        } else if control_type == UIA_ComboBoxControlTypeId {
            value_read_only == Some(false)
        } else {
            false
        };

        if !is_editable {
            if is_direct_focus {
                tracing::debug!(
                    control_type = control_type.0,
                    aria_role = %aria_role,
                    class_name = %class_name,
                    ?value_read_only,
                    ?text_read_only,
                    has_text_edit,
                    has_uia_caret = uia_caret.is_some(),
                    "handwriting_watch: focused element not classified as editable"
                );
            }
            return None;
        }

        let element_rect = elem.CurrentBoundingRectangle().unwrap_or_default();
        let caret_rect = win32_caret.or(uia_caret);

        Some(FocusedInputInfo {
            element_rect,
            caret_rect,
            is_password,
        })
    }

    unsafe fn query_text_pattern_read_only(elem: &IUIAutomationElement) -> Option<bool> {
        let unk = elem.GetCurrentPattern(UIA_TextPatternId).ok()?;
        let tp: IUIAutomationTextPattern = unk.cast().ok()?;
        let range = tp.DocumentRange().ok()?;
        let var = range.GetAttributeValue(UIA_IsReadOnlyAttributeId).ok()?;
        bool::try_from(&var).ok()
    }

    unsafe fn query_win32_caret_rect(fg_tid: u32) -> Option<RECT> {
        if fg_tid == 0 {
            return None;
        }
        let mut gti = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if GetGUIThreadInfo(fg_tid, &mut gti).is_err() || gti.hwndCaret.0.is_null() {
            return None;
        }
        let mut tl = POINT {
            x: gti.rcCaret.left,
            y: gti.rcCaret.top,
        };
        let mut br = POINT {
            x: gti.rcCaret.right,
            y: gti.rcCaret.bottom,
        };
        if !ClientToScreen(gti.hwndCaret, &mut tl).as_bool()
            || !ClientToScreen(gti.hwndCaret, &mut br).as_bool()
        {
            return None;
        }
        let rect = RECT {
            left: tl.x,
            top: tl.y,
            right: br.x.max(tl.x + 2),
            bottom: br.y.max(tl.y + 16),
        };
        if rect_valid(&rect) {
            Some(rect)
        } else {
            None
        }
    }

    unsafe fn query_uia_caret_rect(elem: &IUIAutomationElement) -> Option<RECT> {
        let unk = elem.GetCurrentPattern(UIA_TextPattern2Id).ok()?;
        let tp2: IUIAutomationTextPattern2 = unk.cast().ok()?;
        let mut is_active = windows::Win32::Foundation::BOOL(0);
        let range = tp2.GetCaretRange(&mut is_active).ok()?;
        if !is_active.as_bool() {
            return None;
        }
        let sa = range.GetBoundingRectangles().ok()?;
        if sa.is_null() {
            return None;
        }
        let rect = extract_first_rect_from_safearray(sa);
        let _ = windows::Win32::System::Ole::SafeArrayDestroy(sa);
        rect
    }

    unsafe fn extract_first_rect_from_safearray(
        sa: *mut windows::Win32::System::Com::SAFEARRAY,
    ) -> Option<RECT> {
        use windows::Win32::System::Ole::{
            SafeArrayAccessData, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData,
        };
        let lbound = SafeArrayGetLBound(sa, 1).ok()?;
        let ubound = SafeArrayGetUBound(sa, 1).ok()?;
        let count = ubound - lbound + 1;
        if count < 4 {
            return None;
        }
        let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        SafeArrayAccessData(sa, &mut ptr).ok()?;
        let vals = std::slice::from_raw_parts(ptr as *const f64, 4);
        let x = vals[0];
        let y = vals[1];
        let w = vals[2];
        let h = vals[3];
        let _ = SafeArrayUnaccessData(sa);

        if w <= 0.0 && h <= 0.0 {
            return None;
        }
        Some(RECT {
            left: x.round() as i32,
            top: y.round() as i32,
            right: (x + w.max(2.0)).round() as i32,
            bottom: (y + h.max(16.0)).round() as i32,
        })
    }

    fn rect_valid(r: &RECT) -> bool {
        (r.right - r.left) > 0 && (r.bottom - r.top) > 0
    }

    fn rect_contains_with_margin(r: &RECT, x: i32, y: i32, margin: i32) -> bool {
        x >= r.left - margin
            && x <= r.right + margin
            && y >= r.top - margin
            && y <= r.bottom + margin
    }

    unsafe fn is_point_inside_hwnd(hwnd_raw: isize, x: i32, y: i32) -> bool {
        if hwnd_raw == 0 {
            return false;
        }
        let mut rect = RECT::default();
        if GetWindowRect(HWND(hwnd_raw as *mut _), &mut rect).is_ok() {
            x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom
        } else {
            false
        }
    }

    unsafe fn compute_pad_placement(
        info: &FocusedInputInfo,
        tap_pt: (i32, i32),
    ) -> (i32, i32, i32, i32) {
        let elem = info.element_rect;
        let elem_h = elem.bottom - elem.top;

        // For tall editors (Notepad, Obsidian, Word, big textareas), anchor below the caret
        // or the stylus tap point instead of way down at the bottom of the whole document window.
        let anchor = if rect_valid(&elem) && elem_h <= 180 {
            elem
        } else if let Some(caret) = info.caret_rect {
            caret
        } else if tap_pt.0 != 0 || tap_pt.1 != 0 {
            RECT {
                left: tap_pt.0 - 40,
                top: tap_pt.1 - 18,
                right: tap_pt.0 + 40,
                bottom: tap_pt.1 + 18,
            }
        } else if rect_valid(&elem) {
            RECT {
                left: elem.left,
                top: elem.top,
                right: elem.right,
                bottom: elem.top + 40,
            }
        } else {
            RECT {
                left: 400,
                top: 300,
                right: 600,
                bottom: 340,
            }
        };

        let hmon = if rect_valid(&anchor) {
            MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromPoint(
                POINT {
                    x: tap_pt.0,
                    y: tap_pt.1,
                },
                MONITOR_DEFAULTTONEAREST,
            )
        };

        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            }
        };

        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let scale = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() {
            (dpi_x as f32 / 96.0).max(1.0)
        } else {
            1.0
        };

        let pad_w = (LOGICAL_PAD_WIDTH * scale).round() as i32;
        let pad_h = (LOGICAL_PAD_HEIGHT * scale).round() as i32;
        let gap = (10.0 * scale).round() as i32;
        let margin = (8.0 * scale).round() as i32;

        // Place directly below the input box; flip above if taskbar/bottom edge cuts it off
        let mut y = anchor.bottom + gap;
        if y + pad_h > work.bottom - margin {
            let above = anchor.top - pad_h - gap;
            if above >= work.top + margin {
                y = above;
            } else {
                y = (work.bottom - pad_h - margin).max(work.top + margin);
            }
        }

        // Align horizontally with anchor (centered if anchor is wider than pad, else left-aligned)
        let anchor_w = anchor.right - anchor.left;
        let raw_x = if anchor_w > pad_w {
            anchor.left + (anchor_w - pad_w) / 2
        } else {
            anchor.left
        };
        let max_x = (work.right - pad_w - margin).max(work.left + margin);
        let x = raw_x.clamp(work.left + margin, max_x);

        (x, y, pad_w, pad_h)
    }

    /// Configure a Tauri HWND as a non-activating topmost tool window (`WS_EX_NOACTIVATE`)
    /// and intercept `WM_MOUSEACTIVATE` -> `MA_NOACTIVATE` so clicking/writing on it never
    /// steals keyboard focus from the user's target input box.
    pub fn apply_no_activate_window_style(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next = ex
                | (WS_EX_NOACTIVATE.0 as isize)
                | (WS_EX_TOOLWINDOW.0 as isize)
                | (WS_EX_TOPMOST.0 as isize);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowSubclass(hwnd, Some(no_activate_subclass_proc), SUBCLASS_ID, 0);
        }
    }

    unsafe extern "system" fn no_activate_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _uid_subclass: usize,
        _dw_ref_data: usize,
    ) -> LRESULT {
        if msg == WM_MOUSEACTIVATE {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    /// Atomically position, resize, and show the floating pad without activating it.
    pub fn show_pad_no_activate(hwnd_raw: isize, x_px: i32, y_px: i32, w_px: i32, h_px: i32) {
        if hwnd_raw == 0 {
            return;
        }
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    /// Move the floating pad by delta physical pixels without activating it (for drag-handle).
    pub fn move_pad_no_activate(hwnd_raw: isize, dx: i32, dy: i32) {
        if hwnd_raw == 0 {
            return;
        }
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            let mut r = RECT::default();
            if GetWindowRect(hwnd, &mut r).is_ok() {
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    r.left + dx,
                    r.top + dy,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                );
            }
        }
    }

    pub fn hide_pad_window(hwnd_raw: isize) {
        if hwnd_raw == 0 {
            return;
        }
        unsafe {
            let _ = ShowWindow(HWND(hwnd_raw as *mut _), SW_HIDE);
        }
    }

    /// Compute a centered preview placement on the primary monitor (for Settings "Test Pad" button).
    pub fn preview_pad_placement() -> (i32, i32, i32, i32) {
        unsafe {
            let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let work = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                mi.rcWork
            } else {
                RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040,
                }
            };
            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let scale = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
            {
                (dpi_x as f32 / 96.0).max(1.0)
            } else {
                1.0
            };
            let w = (LOGICAL_PAD_WIDTH * scale).round() as i32;
            let h = (LOGICAL_PAD_HEIGHT * scale).round() as i32;
            let x = work.left + ((work.right - work.left) - w) / 2;
            let y = work.bottom - h - (80.0 * scale).round() as i32;
            (x, y, w, h)
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::HandwritingOverlayAction;

    pub struct HandwritingWatcher;
    impl HandwritingWatcher {
        pub fn start<F>(_initial_enabled: bool, _on_action: F) -> Self
        where
            F: Fn(HandwritingOverlayAction) + Send + Sync + 'static,
        {
            Self
        }
        pub fn set_enabled(&self, _on: bool) {}
        pub fn is_enabled(&self) -> bool {
            false
        }
        pub fn set_tablet_connected(&self, _connected: bool) {}
        pub fn set_pad_hwnd(&self, _hwnd: isize) {}
        pub fn pad_hwnd(&self) -> isize {
            0
        }
        pub fn set_pad_visible(&self, _visible: bool) {}
        pub fn set_preview_mode(&self, _preview: bool) {}
        pub fn target_hwnd(&self) -> isize {
            0
        }
        pub fn set_target_hwnd(&self, _hwnd: isize) {}
        pub fn notify_stylus_tap(&self, _x_px: i32, _y_px: i32, _is_down: bool) {}
    }

    pub fn apply_no_activate_window_style(_hwnd_raw: isize) {}
    pub fn show_pad_no_activate(_hwnd_raw: isize, _x_px: i32, _y_px: i32, _w_px: i32, _h_px: i32) {}
    pub fn move_pad_no_activate(_hwnd_raw: isize, _dx: i32, _dy: i32) {}
    pub fn hide_pad_window(_hwnd_raw: isize) {}
    pub fn preview_pad_placement() -> (i32, i32, i32, i32) {
        (300, 400, 540, 225)
    }
}

pub use imp::{
    apply_no_activate_window_style, hide_pad_window, move_pad_no_activate, preview_pad_placement,
    show_pad_no_activate, HandwritingWatcher,
};
