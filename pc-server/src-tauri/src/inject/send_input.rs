//! Win32 SendInput Backend:
//! - osu! Gaming Mode 1:1 Absolute Mouse (`MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK`)
//! - Trackpad Relative Mouse + Vertical/Horizontal Wheel
//! - Multi-touch Gesture translation (Scroll / Pinch-Zoom / Tap)
//! - HID 6KRO Keyboard Shortcuts (max 6 simultaneous keys + modifiers)

use crate::proto::otl::{TouchEvent, TouchGestureKind};
use std::collections::HashSet;

#[cfg(windows)]
use crate::monitor::virtual_desktop_bounds;

pub struct SendInputClient {
    prev_mouse_buttons: u32,
    prev_modifiers: u32,
    prev_hid_keys: HashSet<u32>,
    deck_modifiers: u32,
    deck_hid_keys: HashSet<u32>,
    stylus_modifiers: u32,
    stylus_hid_keys: HashSet<u32>,
}

impl SendInputClient {
    pub fn new() -> Self {
        Self {
            prev_mouse_buttons: 0,
            prev_modifiers: 0,
            prev_hid_keys: HashSet::new(),
            deck_modifiers: 0,
            deck_hid_keys: HashSet::new(),
            stylus_modifiers: 0,
            stylus_hid_keys: HashSet::new(),
        }
    }

    /// Direct 1:1 absolute mouse injection for osu! Gaming Mode (bypasses Windows Ink smoothing).
    pub fn inject_absolute_mouse(&mut self, px: f64, py: f64, buttons: u32) {
        #[cfg(windows)]
        {
            use windows::Win32::UI::Input::KeyboardAndMouse::{
                SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_MOVE,
                MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT,
            };

            let desktop = virtual_desktop_bounds();
            let norm_x = ((px - desktop.left as f64) / (desktop.width - 1).max(1) as f64)
                .clamp(0.0, 1.0);
            let norm_y = ((py - desktop.top as f64) / (desktop.height - 1).max(1) as f64)
                .clamp(0.0, 1.0);
            let abs_x = (norm_x * 65535.0).round() as i32;
            let abs_y = (norm_y * 65535.0).round() as i32;

            let mut inputs: Vec<INPUT> = Vec::with_capacity(4);
            inputs.push(INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: abs_x,
                        dy: abs_y,
                        mouseData: 0,
                        dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });

            self.append_button_transitions(&mut inputs, buttons);
            self.prev_mouse_buttons = buttons;

            unsafe {
                let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (px, py, buttons);
        }
    }

    pub fn inject_relative_mouse(
        &mut self,
        dx: i32,
        dy: i32,
        buttons: u32,
        wheel: i32,
        h_wheel: i32,
    ) {
        #[cfg(windows)]
        {
            use windows::Win32::UI::Input::KeyboardAndMouse::{
                SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_MOVE,
                MOUSEEVENTF_WHEEL, MOUSEINPUT,
            };

            let mut inputs: Vec<INPUT> = Vec::with_capacity(6);
            if dx != 0 || dy != 0 {
                inputs.push(INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dx,
                            dy,
                            mouseData: 0,
                            dwFlags: MOUSEEVENTF_MOVE,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                });
            }
            if wheel != 0 {
                inputs.push(INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dx: 0,
                            dy: 0,
                            mouseData: wheel as u32,
                            dwFlags: MOUSEEVENTF_WHEEL,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                });
            }
            if h_wheel != 0 {
                inputs.push(INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dx: 0,
                            dy: 0,
                            mouseData: h_wheel as u32,
                            dwFlags: MOUSEEVENTF_HWHEEL,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                });
            }

            self.append_button_transitions(&mut inputs, buttons);
            self.prev_mouse_buttons = buttons;

            if !inputs.is_empty() {
                unsafe {
                    let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (dx, dy, buttons, wheel, h_wheel);
        }
    }

    pub fn inject_touch_gesture(&mut self, ev: &TouchEvent) {
        let kind = TouchGestureKind::try_from(ev.gesture).unwrap_or(TouchGestureKind::TouchGestureNone);
        match kind {
            TouchGestureKind::TouchGestureScroll => {
                let v = (ev.delta_y * 120.0).round() as i32;
                let h = (ev.delta_x * 120.0).round() as i32;
                self.inject_relative_mouse(0, 0, self.prev_mouse_buttons, v, h);
            }
            TouchGestureKind::TouchGestureZoom => {
                // Send Ctrl + Mouse Wheel for canvas zoom (Photoshop / CSP / Krita / Browser)
                let delta = (ev.scale_delta * 120.0).round() as i32;
                if delta != 0 {
                    #[cfg(windows)]
                    self.send_ctrl_wheel(delta);
                }
            }
            TouchGestureKind::TouchGestureTapLeft => {
                self.inject_relative_mouse(0, 0, 1, 0, 0);
                self.inject_relative_mouse(0, 0, 0, 0, 0);
            }
            TouchGestureKind::TouchGestureTapRight => {
                self.inject_relative_mouse(0, 0, 2, 0, 0);
                self.inject_relative_mouse(0, 0, 0, 0, 0);
            }
            TouchGestureKind::TouchGestureDoubleTap => {
                for _ in 0..2 {
                    self.inject_relative_mouse(0, 0, 1, 0, 0);
                    self.inject_relative_mouse(0, 0, 0, 0, 0);
                }
            }
            TouchGestureKind::TouchGestureNone => {}
        }
    }

    /// HID 6KRO keyboard event injection from tablet shortcut deck (clamped to max 6 keys).
    pub fn inject_keyboard(&mut self, modifiers: u32, hid_key_codes: &[u32]) {
        self.deck_modifiers = modifiers;
        self.deck_hid_keys = hid_key_codes
            .iter()
            .copied()
            .filter(|&k| k != 0)
            .take(6)
            .collect();
        self.sync_combined_keyboard();
    }

    /// Update held keyboard shortcuts originating from stylus buttons without clobbering sidebar deck keys.
    pub fn set_stylus_keyboard(&mut self, modifiers: u32, hid_key_codes: &HashSet<u32>) {
        self.stylus_modifiers = modifiers;
        self.stylus_hid_keys = hid_key_codes.iter().copied().filter(|&k| k != 0).take(6).collect();
        self.sync_combined_keyboard();
    }

    /// Fire a one-shot keyboard shortcut tap (press + immediate release) from a stylus button.
    pub fn tap_stylus_shortcut(&mut self, modifiers: u32, hid_key_codes: &[u32]) {
        let prev_mod = self.stylus_modifiers;
        let prev_keys = self.stylus_hid_keys.clone();
        self.stylus_modifiers = prev_mod | modifiers;
        for &k in hid_key_codes.iter().filter(|&&k| k != 0).take(6) {
            self.stylus_hid_keys.insert(k);
        }
        self.sync_combined_keyboard();
        self.stylus_modifiers = prev_mod;
        self.stylus_hid_keys = prev_keys;
        self.sync_combined_keyboard();
    }

    /// Press or release mouse buttons from a stylus button binding.
    pub fn set_mouse_buttons(&mut self, buttons: u32) {
        self.inject_relative_mouse(0, 0, buttons, 0, 0);
    }

    fn sync_combined_keyboard(&mut self) {
        let modifiers = self.deck_modifiers | self.stylus_modifiers;
        let clamped: HashSet<u32> = self
            .deck_hid_keys
            .union(&self.stylus_hid_keys)
            .copied()
            .filter(|&k| k != 0)
            .take(6)
            .collect();

        #[cfg(windows)]
        {
            use windows::Win32::UI::Input::KeyboardAndMouse::{
                SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
            };

            let mut inputs: Vec<INPUT> = Vec::new();

            // 1. Modifier transitions
            let mod_vks: [(u32, u16); 8] = [
                (1 << 0, 0xA2), // VK_LCONTROL
                (1 << 1, 0xA0), // VK_LSHIFT
                (1 << 2, 0xA4), // VK_LMENU (LAlt)
                (1 << 3, 0x5B), // VK_LWIN
                (1 << 4, 0xA3), // VK_RCONTROL
                (1 << 5, 0xA1), // VK_RSHIFT
                (1 << 6, 0xA5), // VK_RMENU (RAlt)
                (1 << 7, 0x5C), // VK_RWIN
            ];

            // Press newly active modifiers first
            for (mask, vk) in mod_vks {
                let was = (self.prev_modifiers & mask) != 0;
                let now = (modifiers & mask) != 0;
                if !was && now {
                    inputs.push(INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VIRTUAL_KEY(vk),
                                ..Default::default()
                            },
                        },
                    });
                }
            }

            // 2. Release keys no longer held
            for &old_hid in &self.prev_hid_keys {
                if !clamped.contains(&old_hid) {
                    if let Some(vk) = hid_usage_to_vk(old_hid) {
                        inputs.push(INPUT {
                            r#type: INPUT_KEYBOARD,
                            Anonymous: INPUT_0 {
                                ki: KEYBDINPUT {
                                    wVk: VIRTUAL_KEY(vk),
                                    dwFlags: KEYEVENTF_KEYUP,
                                    ..Default::default()
                                },
                            },
                        });
                    }
                }
            }

            // 3. Press newly held keys
            for &new_hid in &clamped {
                if !self.prev_hid_keys.contains(&new_hid) {
                    if let Some(vk) = hid_usage_to_vk(new_hid) {
                        inputs.push(INPUT {
                            r#type: INPUT_KEYBOARD,
                            Anonymous: INPUT_0 {
                                ki: KEYBDINPUT {
                                    wVk: VIRTUAL_KEY(vk),
                                    ..Default::default()
                                },
                            },
                        });
                    }
                }
            }

            // 4. Release modifiers no longer held
            for (mask, vk) in mod_vks {
                let was = (self.prev_modifiers & mask) != 0;
                let now = (modifiers & mask) != 0;
                if was && !now {
                    inputs.push(INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VIRTUAL_KEY(vk),
                                dwFlags: KEYEVENTF_KEYUP,
                                ..Default::default()
                            },
                        },
                    });
                }
            }

            if !inputs.is_empty() {
                unsafe {
                    let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
                }
            }
        }

        self.prev_modifiers = modifiers;
        self.prev_hid_keys = clamped;
    }

    #[cfg(windows)]
    fn append_button_transitions(
        &self,
        inputs: &mut Vec<windows::Win32::UI::Input::KeyboardAndMouse::INPUT>,
        new_buttons: u32,
    ) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
            MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN,
            MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
        };

        let mut push_btn = |flag, data: u32| {
            inputs.push(INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: data,
                        dwFlags: flag,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        };

        let changed = self.prev_mouse_buttons ^ new_buttons;
        if (changed & 1) != 0 {
            push_btn(
                if (new_buttons & 1) != 0 {
                    MOUSEEVENTF_LEFTDOWN
                } else {
                    MOUSEEVENTF_LEFTUP
                },
                0,
            );
        }
        if (changed & 2) != 0 {
            push_btn(
                if (new_buttons & 2) != 0 {
                    MOUSEEVENTF_RIGHTDOWN
                } else {
                    MOUSEEVENTF_RIGHTUP
                },
                0,
            );
        }
        if (changed & 4) != 0 {
            push_btn(
                if (new_buttons & 4) != 0 {
                    MOUSEEVENTF_MIDDLEDOWN
                } else {
                    MOUSEEVENTF_MIDDLEUP
                },
                0,
            );
        }
        if (changed & 8) != 0 {
            push_btn(
                if (new_buttons & 8) != 0 {
                    MOUSEEVENTF_XDOWN
                } else {
                    MOUSEEVENTF_XUP
                },
                1,
            );
        }
        if (changed & 16) != 0 {
            push_btn(
                if (new_buttons & 16) != 0 {
                    MOUSEEVENTF_XDOWN
                } else {
                    MOUSEEVENTF_XUP
                },
                2,
            );
        }
    }

    #[cfg(windows)]
    fn send_ctrl_wheel(&self, wheel: i32) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
            MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY,
        };
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0x11), // VK_CONTROL
                        ..Default::default()
                    },
                },
            },
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        mouseData: wheel as u32,
                        dwFlags: MOUSEEVENTF_WHEEL,
                        ..Default::default()
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0x11),
                        dwFlags: KEYEVENTF_KEYUP,
                        ..Default::default()
                    },
                },
            },
        ];
        unsafe {
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

/// Map standard USB HID Keyboard/Keypad Usage ID (Page 0x07) to Windows Virtual-Key code.
pub fn hid_usage_to_vk(usage: u32) -> Option<u16> {
    match usage {
        0x04..=0x1D => Some((0x41 + (usage - 0x04)) as u16), // A..Z
        0x1E..=0x26 => Some((0x31 + (usage - 0x1E)) as u16), // 1..9
        0x27 => Some(0x30),                                   // 0
        0x28 => Some(0x0D),                                   // Enter
        0x29 => Some(0x1B),                                   // Escape
        0x2A => Some(0x08),                                   // Backspace
        0x2B => Some(0x09),                                   // Tab
        0x2C => Some(0x20),                                   // Space
        0x2D => Some(0xBD),                                   // - _
        0x2E => Some(0xBB),                                   // = +
        0x2F => Some(0xDB),                                   // [ { (Decrease brush size)
        0x30 => Some(0xDD),                                   // ] } (Increase brush size)
        0x31 => Some(0xDC),                                   // \ |
        0x33 => Some(0xBA),                                   // ; :
        0x34 => Some(0xDE),                                   // ' "
        0x35 => Some(0xC0),                                   // ` ~
        0x36 => Some(0xBC),                                   // , <
        0x37 => Some(0xBE),                                   // . >
        0x38 => Some(0xBF),                                   // / ?
        0x39 => Some(0x14),                                   // CapsLock
        0x3A..=0x45 => Some((0x70 + (usage - 0x3A)) as u16), // F1..F12
        0x46 => Some(0x2C),                                   // PrintScreen
        0x49 => Some(0x2D),                                   // Insert
        0x4A => Some(0x24),                                   // Home
        0x4B => Some(0x21),                                   // PageUp
        0x4C => Some(0x2E),                                   // Delete
        0x4D => Some(0x23),                                   // End
        0x4E => Some(0x22),                                   // PageDown
        0x4F => Some(0x27),                                   // RightArrow
        0x50 => Some(0x25),                                   // LeftArrow
        0x51 => Some(0x28),                                   // DownArrow
        0x52 => Some(0x26),                                   // UpArrow
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hid_usage_mapping_covers_common_art_and_osu_keys() {
        assert_eq!(hid_usage_to_vk(0x1D), Some(b'Z' as u16)); // Z (Undo / osu! key 1)
        assert_eq!(hid_usage_to_vk(0x1B), Some(b'X' as u16)); // X (osu! key 2)
        assert_eq!(hid_usage_to_vk(0x2F), Some(0xDB));        // [ brush smaller
        assert_eq!(hid_usage_to_vk(0x30), Some(0xDD));        // ] brush larger
        assert_eq!(hid_usage_to_vk(0x2C), Some(0x20));        // Space pan
    }
}
