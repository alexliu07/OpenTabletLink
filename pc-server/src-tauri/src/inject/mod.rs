pub mod send_input;
pub mod synthetic_pen;
pub mod vmulti_hid;

use crate::monitor::{MonitorDescriptor, RectPx};
use crate::profiles::StylusButtonAction;
use crate::proto::otl::{AbsoluteMouseEvent, KeyboardEvent, MouseEvent, PenEvent, TouchEvent};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;

type StylusTapCallback = Arc<dyn Fn(i32, i32, bool) + Send + Sync>;

#[derive(Debug, Clone)]
pub struct InjectorCapabilities {
    pub active_backend: String, // "synthetic" | "vmulti"
    pub synthetic_available: bool,
    pub subpixel_available: bool,
    pub vmulti_available: bool,
}

struct InjectorInner {
    monitors: Vec<MonitorDescriptor>,
    selected_monitor_index: i32,
    pressure_sensitivity: f32,
    active_backend: String,
    synthetic: synthetic_pen::SyntheticPenClient,
    vmulti: vmulti_hid::VhidClient,
    send_input: send_input::SendInputClient,
    stylus_actions: [StylusButtonAction; 7],
    prev_stylus_button_mask: u32,
    stylus_mouse_buttons: u32,
    prev_tip_down: bool,
    on_stylus_tap: Option<StylusTapCallback>,
}

pub struct InputInjector {
    inner: Mutex<InjectorInner>,
}

impl InputInjector {
    pub fn new(monitors: Vec<MonitorDescriptor>, selected_monitor_index: i32) -> Self {
        let synthetic = synthetic_pen::SyntheticPenClient::new();
        let vmulti = vmulti_hid::VhidClient::new();
        let send_input = send_input::SendInputClient::new();

        let active_backend = if synthetic.is_available() {
            "synthetic".to_string()
        } else if vmulti.is_available() {
            "vmulti".to_string()
        } else {
            "synthetic".to_string()
        };

        tracing::info!(
            active = %active_backend,
            synthetic = synthetic.is_available(),
            subpixel = synthetic.is_subpixel(),
            vmulti = vmulti.is_available(),
            "InputInjector initialized"
        );

        Self {
            inner: Mutex::new(InjectorInner {
                monitors,
                selected_monitor_index,
                pressure_sensitivity: 1.0,
                active_backend,
                synthetic,
                vmulti,
                send_input,
                stylus_actions: [
                    StylusButtonAction::Disabled,
                    StylusButtonAction::Disabled,
                    StylusButtonAction::Disabled,
                    StylusButtonAction::Disabled,
                    StylusButtonAction::Disabled,
                    StylusButtonAction::Disabled,
                    StylusButtonAction::Disabled,
                ],
                prev_stylus_button_mask: 0,
                stylus_mouse_buttons: 0,
                prev_tip_down: false,
                on_stylus_tap: None,
            }),
        }
    }

    pub fn set_stylus_tap_listener(&self, cb: StylusTapCallback) {
        self.inner.lock().on_stylus_tap = Some(cb);
    }

    pub fn set_stylus_button_actions(&self, actions: [StylusButtonAction; 7]) {
        let mut g = self.inner.lock();
        if g.stylus_actions == actions {
            return;
        }
        Self::release_stylus_button_side_effects(&mut g);
        g.stylus_actions = actions;
    }

    fn release_stylus_button_side_effects(g: &mut InjectorInner) {
        g.prev_stylus_button_mask = 0;
        g.send_input.set_stylus_keyboard(0, &HashSet::new());
        if g.stylus_mouse_buttons != 0 {
            g.stylus_mouse_buttons = 0;
            g.send_input.set_mouse_buttons(0);
        }
    }

    pub fn capabilities(&self) -> InjectorCapabilities {
        let g = self.inner.lock();
        InjectorCapabilities {
            active_backend: g.active_backend.clone(),
            synthetic_available: g.synthetic.is_available(),
            subpixel_available: g.synthetic.is_subpixel(),
            vmulti_available: g.vmulti.is_available(),
        }
    }

    pub fn update_monitors(&self, monitors: Vec<MonitorDescriptor>, selected_monitor_index: i32) {
        let mut g = self.inner.lock();
        g.monitors = monitors;
        g.selected_monitor_index = selected_monitor_index;
        g.synthetic.on_desktop_changed();
    }

    pub fn set_pressure_sensitivity(&self, sensitivity: f32) {
        self.inner.lock().pressure_sensitivity = sensitivity.clamp(0.5, 3.0);
    }

    pub fn set_backend(&self, backend: &str) -> Result<(), String> {
        let mut g = self.inner.lock();
        match backend {
            "synthetic" => {
                if !g.synthetic.is_available() {
                    return Err("Windows Synthetic Pointer API (Win10 1809+) is not available".into());
                }
                g.vmulti.release_pen();
                g.active_backend = "synthetic".into();
                Ok(())
            }
            "vmulti" => {
                g.vmulti.reconnect();
                if !g.vmulti.is_available() {
                    return Err("vmulti Virtual HID driver is not installed or not ready".into());
                }
                g.synthetic.release_pen();
                g.active_backend = "vmulti".into();
                Ok(())
            }
            other => Err(format!("Unknown backend: {other}")),
        }
    }

    pub fn inject_pen(&self, ev: &PenEvent) {
        let mut g = self.inner.lock();
        let rect = resolve_target_rect(
            &g.monitors,
            g.selected_monitor_index,
            ev.has_target_rect,
            ev.target_left,
            ev.target_top,
            ev.target_right,
            ev.target_bottom,
        );

        let nx = ev.x.clamp(0.0, 1.0);
        let ny = ev.y.clamp(0.0, 1.0);
        let px = rect.left as f64 + nx as f64 * (rect.width - 1).max(1) as f64;
        let py = rect.top as f64 + ny as f64 * (rect.height - 1).max(1) as f64;

        let adjusted_pressure = apply_pressure_sensitivity(ev.pressure, g.pressure_sensitivity);

        // Resolve hardware stylus button bitmask against PC global / per-app bindings
        let raw_mask = if ev.has_button_mask {
            ev.button_mask
        } else {
            (if ev.barrel_button { 1 << 0 } else { 0 }) | (if ev.eraser { 1 << 2 } else { 0 })
        };
        let prev_mask = g.prev_stylus_button_mask;
        g.prev_stylus_button_mask = raw_mask;

        let mut effective_barrel = false;
        let mut effective_eraser = false;
        let mut held_kbd_mods = 0u32;
        let mut held_kbd_keys = HashSet::new();
        let mut tap_shortcuts: Vec<(u32, Vec<u32>)> = Vec::new();
        let mut new_mouse_buttons = 0u32;

        for (slot_idx, action) in g.stylus_actions.iter().enumerate() {
            let bit = 1u32 << slot_idx;
            let pressed = (raw_mask & bit) != 0;
            let was_pressed = (prev_mask & bit) != 0;

            match action {
                StylusButtonAction::BarrelButton => {
                    if pressed {
                        effective_barrel = true;
                    }
                }
                StylusButtonAction::EraserHold => {
                    if pressed {
                        effective_eraser = true;
                    }
                }
                StylusButtonAction::Shortcut {
                    modifiers,
                    hid_key_codes,
                    hold_mode,
                } => {
                    if *hold_mode {
                        if pressed {
                            held_kbd_mods |= *modifiers;
                            for &k in hid_key_codes {
                                held_kbd_keys.insert(k);
                            }
                        }
                    } else if pressed && !was_pressed {
                        tap_shortcuts.push((*modifiers, hid_key_codes.clone()));
                    }
                }
                StylusButtonAction::MouseButton { button } => {
                    if pressed {
                        new_mouse_buttons |= *button;
                    }
                }
                StylusButtonAction::GeneralShortcut { .. }
                | StylusButtonAction::AppShortcut { .. }
                | StylusButtonAction::Disabled => {}
            }
        }

        if raw_mask != prev_mask {
            g.send_input.set_stylus_keyboard(held_kbd_mods, &held_kbd_keys);
            for (mods, keys) in tap_shortcuts {
                g.send_input.tap_stylus_shortcut(mods, &keys);
            }
            if new_mouse_buttons != g.stylus_mouse_buttons {
                g.stylus_mouse_buttons = new_mouse_buttons;
                g.send_input.set_mouse_buttons(new_mouse_buttons);
            }
        }

        if g.active_backend == "synthetic" && g.synthetic.is_available() {
            // SyntheticPenClient handles state-machine resync & HSYNTHETICPOINTERDEVICE recreation
            // internally. Never silently switch the session permanently to vmulti on transient
            // failures (e.g. UIPI / lock screen / fullscreen transition).
            let _ = g.synthetic.inject_pen(
                px,
                py,
                adjusted_pressure,
                ev.tilt_x,
                ev.tilt_y,
                ev.twist,
                ev.in_range,
                ev.tip_down,
                effective_barrel,
                effective_eraser,
            );
        } else if g.active_backend == "vmulti" && g.vmulti.is_available() {
            let ok = g.vmulti.inject_pen(
                nx,
                ny,
                adjusted_pressure,
                ev.tilt_x,
                ev.tilt_y,
                ev.in_range,
                ev.tip_down,
                effective_barrel,
                effective_eraser,
            );
            if !ok {
                g.vmulti.reconnect();
            }
        } else {
            // Ultimate fallback if neither pen API nor vmulti is present: absolute mouse via SendInput
            let buttons = (if ev.tip_down { 1 } else { 0 }) | (if effective_barrel { 2 } else { 0 });
            g.send_input.inject_absolute_mouse(px, py, buttons);
        }
        let tap_transition = if ev.tip_down != g.prev_tip_down {
            g.prev_tip_down = ev.tip_down;
            g.on_stylus_tap
                .clone()
                .map(|cb| (cb, px.round() as i32, py.round() as i32, ev.tip_down))
        } else {
            None
        };

        drop(g);

        if let Some((cb, tx, ty, down)) = tap_transition {
            cb(tx, ty, down);
        }
    }

    pub fn on_pen_stream_started(&self) {
        let mut g = self.inner.lock();
        g.prev_tip_down = false;
        Self::release_stylus_button_side_effects(&mut g);
        g.synthetic.reset_on_new_session();
    }

    pub fn release_pen(&self) {
        let mut g = self.inner.lock();
        g.prev_tip_down = false;
        Self::release_stylus_button_side_effects(&mut g);
        g.synthetic.release_pen();
        g.vmulti.release_pen();
    }

    /// osu! Gaming Mode: direct 1:1 absolute mouse injection via Win32 SendInput (no cursor smoothing).
    pub fn inject_absolute_mouse(&self, ev: &AbsoluteMouseEvent) {
        let mut g = self.inner.lock();
        let rect = resolve_target_rect(
            &g.monitors,
            g.selected_monitor_index,
            ev.has_target_rect,
            ev.target_left,
            ev.target_top,
            ev.target_right,
            ev.target_bottom,
        );
        let nx = ev.x.clamp(0.0, 1.0);
        let ny = ev.y.clamp(0.0, 1.0);
        let px = rect.left as f64 + nx as f64 * (rect.width - 1).max(1) as f64;
        let py = rect.top as f64 + ny as f64 * (rect.height - 1).max(1) as f64;
        g.send_input.inject_absolute_mouse(px, py, ev.buttons);
    }

    pub fn inject_relative_mouse(&self, ev: &MouseEvent) {
        let mut g = self.inner.lock();
        g.send_input
            .inject_relative_mouse(ev.dx, ev.dy, ev.buttons, ev.wheel, ev.h_wheel);
    }

    pub fn inject_touch_gesture(&self, ev: &TouchEvent) {
        let mut g = self.inner.lock();
        g.send_input.inject_touch_gesture(ev);
    }

    pub fn inject_keyboard(&self, ev: &KeyboardEvent) {
        let mut g = self.inner.lock();
        g.send_input.inject_keyboard(ev.modifiers, &ev.hid_key_codes);
    }
}

pub fn apply_pressure_sensitivity(raw_pressure: f32, sensitivity: f32) -> f32 {
    let p = raw_pressure.clamp(0.0, 1.0);
    if p <= 0.0 {
        return 0.0;
    }
    // Sensitivity 0.5..3.0 acts as an ergonomic power/gain curve:
    // 1.0 = linear, >1.0 = lighter touch reaches higher pressure, <1.0 = firmer press required.
    let exp = 1.0 / sensitivity.clamp(0.5, 3.0);
    p.powf(exp).clamp(0.0, 1.0)
}

pub fn resolve_target_rect(
    monitors: &[MonitorDescriptor],
    selected_idx: i32,
    has_sub_rect: bool,
    sub_left: f32,
    sub_top: f32,
    sub_right: f32,
    sub_bottom: f32,
) -> RectPx {
    let base = if selected_idx < 0 {
        RectPx::union_all(monitors)
    } else if let Some(m) = monitors.get(selected_idx as usize) {
        RectPx {
            left: m.x,
            top: m.y,
            width: m.width,
            height: m.height,
        }
    } else {
        RectPx::union_all(monitors)
    };

    if !has_sub_rect {
        return base;
    }

    let l = sub_left.clamp(0.0, 0.99);
    let t = sub_top.clamp(0.0, 0.99);
    let r = sub_right.clamp(l + 0.01, 1.0);
    let b = sub_bottom.clamp(t + 0.01, 1.0);

    RectPx {
        left: base.left + (l * base.width as f32).round() as i32,
        top: base.top + (t * base.height as f32).round() as i32,
        width: ((r - l) * base.width as f32).round().max(1.0) as i32,
        height: ((b - t) * base.height as f32).round().max(1.0) as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_curve_clamps_properly() {
        assert_eq!(apply_pressure_sensitivity(0.0, 2.0), 0.0);
        assert_eq!(apply_pressure_sensitivity(1.0, 0.5), 1.0);
        assert!(apply_pressure_sensitivity(0.5, 2.0) > 0.5);
        assert!(apply_pressure_sensitivity(0.5, 0.5) < 0.5);
    }

    #[test]
    fn target_rect_subcrop_works() {
        let mons = vec![MonitorDescriptor {
            index: 0,
            name: "Main".into(),
            x: 1920,
            y: 0,
            width: 2560,
            height: 1440,
            rotation_degrees: 0,
            is_primary: true,
            scale_factor: 1.0,
        }];
        let r = resolve_target_rect(&mons, 0, true, 0.25, 0.5, 0.75, 1.0);
        assert_eq!(r.left, 1920 + 640);
        assert_eq!(r.top, 720);
        assert_eq!(r.width, 1280);
        assert_eq!(r.height, 720);
    }
}
