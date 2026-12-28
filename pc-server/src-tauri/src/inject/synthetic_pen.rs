//! Windows 10 1809+ Driverless Synthetic Pen Injection Backend.
//!
//! Dynamically resolves `CreateSyntheticPointerDevice`, `CreateSyntheticPointerDevice2`
//! (for sub-pixel HIMETRIC precision via `SDCO_PHYSICAL_SIZE`), `InjectSyntheticPointerInput`,
//! and `DestroySyntheticPointerDevice` from `user32.dll`, plus creates an idle `PT_TOUCH`
//! presence device mirroring VirtualTablet Server's `SyntheticPenClient`.

#[cfg(windows)]
mod imp {
    use crate::monitor::virtual_desktop_bounds;
    use std::ffi::c_void;
    use std::time::{Duration, Instant};
    use windows::core::PCSTR;
    use windows::Win32::Foundation::{GetLastError, BOOL, POINT, RECT};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    use windows::Win32::UI::Controls::{
        POINTER_FEEDBACK_NONE, POINTER_TYPE_INFO, POINTER_TYPE_INFO_0,
    };
    use windows::Win32::UI::Input::Pointer::{
        POINTER_FLAG_DOWN, POINTER_FLAG_INCONTACT, POINTER_FLAG_INRANGE, POINTER_FLAG_UP,
        POINTER_FLAG_UPDATE, POINTER_INFO, POINTER_PEN_INFO,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        PEN_FLAG_BARREL, PEN_FLAG_ERASER, PEN_FLAG_INVERTED, PEN_FLAG_NONE, PEN_MASK_PRESSURE,
        PEN_MASK_ROTATION, PEN_MASK_TILT_X, PEN_MASK_TILT_Y, PT_PEN, PT_TOUCH,
    };

    type HSYNTHETICPOINTERDEVICE = *mut c_void;

    type FnCreateSyntheticPointerDevice = unsafe extern "system" fn(
        pointer_type: u32,
        max_count: u32,
        mode: u32,
    ) -> HSYNTHETICPOINTERDEVICE;

    type FnInjectSyntheticPointerInput = unsafe extern "system" fn(
        device: HSYNTHETICPOINTERDEVICE,
        pointer_info: *const POINTER_TYPE_INFO,
        count: u32,
    ) -> BOOL;

    type FnDestroySyntheticPointerDevice =
        unsafe extern "system" fn(device: HSYNTHETICPOINTERDEVICE);

    // Windows 11 / modern Win10 extended API for HIMETRIC physical size sub-pixel precision
    #[repr(C)]
    struct SyntheticPointerDeviceConfig {
        size: u32,
        options: u32,
        physical_width_himetric: u32,
        physical_height_himetric: u32,
    }

    type FnCreateSyntheticPointerDevice2 = unsafe extern "system" fn(
        pointer_type: u32,
        max_count: u32,
        mode: u32,
        config: *const SyntheticPointerDeviceConfig,
    ) -> HSYNTHETICPOINTERDEVICE;

    const SDCO_PHYSICAL_SIZE: u32 = 0x1;
    const ERROR_ACCESS_DENIED: u32 = 5;
    const RECREATE_COOLDOWN: Duration = Duration::from_millis(500);

    pub struct SyntheticPenClient {
        pen_device: HSYNTHETICPOINTERDEVICE,
        touch_presence: HSYNTHETICPOINTERDEVICE,
        fn_create: Option<FnCreateSyntheticPointerDevice>,
        fn_create2: Option<FnCreateSyntheticPointerDevice2>,
        fn_inject: Option<FnInjectSyntheticPointerInput>,
        fn_destroy: Option<FnDestroySyntheticPointerDevice>,
        subpixel: bool,
        desktop_w: i32,
        desktop_h: i32,
        was_in_range: bool,
        was_in_contact: bool,
        last_px: f64,
        last_py: f64,
        consecutive_failures: u32,
        needs_resync: bool,
        last_recreate_at: Option<Instant>,
    }

    unsafe impl Send for SyntheticPenClient {}

    impl SyntheticPenClient {
        pub fn new() -> Self {
            let mut client = Self {
                pen_device: std::ptr::null_mut(),
                touch_presence: std::ptr::null_mut(),
                fn_create: None,
                fn_create2: None,
                fn_inject: None,
                fn_destroy: None,
                subpixel: false,
                desktop_w: 0,
                desktop_h: 0,
                was_in_range: false,
                was_in_contact: false,
                last_px: 0.0,
                last_py: 0.0,
                consecutive_failures: 0,
                needs_resync: false,
                last_recreate_at: None,
            };
            client.load_apis();
            client.create_devices();
            client
        }

        fn load_apis(&mut self) {
            unsafe {
                let Ok(hmod) = GetModuleHandleA(PCSTR(b"user32.dll\0".as_ptr())) else {
                    return;
                };
                if let Some(p) = GetProcAddress(hmod, PCSTR(b"CreateSyntheticPointerDevice\0".as_ptr())) {
                    self.fn_create = Some(std::mem::transmute(p));
                }
                if let Some(p) = GetProcAddress(hmod, PCSTR(b"CreateSyntheticPointerDevice2\0".as_ptr())) {
                    self.fn_create2 = Some(std::mem::transmute(p));
                }
                if let Some(p) = GetProcAddress(hmod, PCSTR(b"InjectSyntheticPointerInput\0".as_ptr())) {
                    self.fn_inject = Some(std::mem::transmute(p));
                }
                if let Some(p) = GetProcAddress(hmod, PCSTR(b"DestroySyntheticPointerDevice\0".as_ptr())) {
                    self.fn_destroy = Some(std::mem::transmute(p));
                }
            }
        }

        fn destroy_devices(&mut self) {
            unsafe {
                if let Some(destroy) = self.fn_destroy {
                    if !self.pen_device.is_null() {
                        destroy(self.pen_device);
                        self.pen_device = std::ptr::null_mut();
                    }
                    if !self.touch_presence.is_null() {
                        destroy(self.touch_presence);
                        self.touch_presence = std::ptr::null_mut();
                    }
                } else {
                    self.pen_device = std::ptr::null_mut();
                    self.touch_presence = std::ptr::null_mut();
                }
            }
        }

        fn create_devices(&mut self) {
            let desktop = virtual_desktop_bounds();
            self.desktop_w = desktop.width;
            self.desktop_h = desktop.height;

            let allow_subpixel = std::env::var("VT_PEN_PHYSICAL_SIZE")
                .map(|v| v != "0")
                .unwrap_or(true);

            unsafe {
                if allow_subpixel {
                    if let Some(create2) = self.fn_create2 {
                        // Request high-resolution HIMETRIC extents (~10 units/px) for sub-pixel strokes
                        let cfg = SyntheticPointerDeviceConfig {
                            size: std::mem::size_of::<SyntheticPointerDeviceConfig>() as u32,
                            options: SDCO_PHYSICAL_SIZE,
                            physical_width_himetric: (desktop.width.max(1) as u32).saturating_mul(10),
                            physical_height_himetric: (desktop.height.max(1) as u32).saturating_mul(10),
                        };
                        let dev = create2(PT_PEN.0 as u32, 1, POINTER_FEEDBACK_NONE.0 as u32, &cfg);
                        if !dev.is_null() {
                            self.pen_device = dev;
                            self.subpixel = true;
                            tracing::info!(
                                w = desktop.width,
                                h = desktop.height,
                                "SyntheticPenClient: sub-pixel PT_PEN device created"
                            );
                        }
                    }
                }

                if self.pen_device.is_null() {
                    if let Some(create) = self.fn_create {
                        let dev = create(PT_PEN.0 as u32, 1, POINTER_FEEDBACK_NONE.0 as u32);
                        if !dev.is_null() {
                            self.pen_device = dev;
                            self.subpixel = false;
                            tracing::info!("SyntheticPenClient: whole-pixel PT_PEN device created");
                        }
                    }
                }

                if self.touch_presence.is_null() {
                    if let Some(create) = self.fn_create {
                        self.touch_presence =
                            create(PT_TOUCH.0 as u32, 1, POINTER_FEEDBACK_NONE.0 as u32);
                    }
                }
            }
        }

        fn recreate_devices(&mut self, reason: &str) {
            tracing::info!(reason, "SyntheticPenClient: recreating synthetic pointer device");
            self.last_recreate_at = Some(Instant::now());
            self.destroy_devices();
            self.was_in_range = false;
            self.was_in_contact = false;
            self.consecutive_failures = 0;
            self.needs_resync = false;
            self.create_devices();
        }

        pub fn is_available(&self) -> bool {
            self.fn_inject.is_some() && (self.fn_create.is_some() || self.fn_create2.is_some())
        }

        pub fn is_subpixel(&self) -> bool {
            self.subpixel
        }

        pub fn on_desktop_changed(&mut self) {
            let desktop = virtual_desktop_bounds();
            if desktop.width == self.desktop_w && desktop.height == self.desktop_h && !self.pen_device.is_null() {
                return;
            }
            self.release_pen();
            self.recreate_devices("desktop bounds changed");
        }

        pub fn reset_on_new_session(&mut self) {
            if self.pen_device.is_null() || self.consecutive_failures > 0 || self.needs_resync {
                self.recreate_devices("new pen session recovery");
            } else {
                self.release_pen();
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn try_inject_once(
            &mut self,
            px: f64,
            py: f64,
            pressure: f32,
            tilt_x: f32,
            tilt_y: f32,
            twist: f32,
            in_range: bool,
            tip_down: bool,
            barrel: bool,
            eraser: bool,
        ) -> (bool, u32) {
            let Some(inject) = self.fn_inject else {
                return (false, 0);
            };
            if self.pen_device.is_null() {
                return (false, 6); // ERROR_INVALID_HANDLE
            }

            let contact = in_range && tip_down;
            let flags = if !in_range {
                if self.was_in_contact {
                    POINTER_FLAG_UP
                } else {
                    POINTER_FLAG_UPDATE
                }
            } else if contact && !self.was_in_contact {
                POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT | POINTER_FLAG_DOWN
            } else if !contact && self.was_in_contact {
                POINTER_FLAG_INRANGE | POINTER_FLAG_UP
            } else if contact {
                POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT | POINTER_FLAG_UPDATE
            } else {
                POINTER_FLAG_INRANGE | POINTER_FLAG_UPDATE
            };

            let mut pen_flags = PEN_FLAG_NONE;
            if barrel {
                pen_flags |= PEN_FLAG_BARREL;
            }
            if eraser {
                pen_flags |= PEN_FLAG_ERASER | PEN_FLAG_INVERTED;
            }

            // Windows POINTER_PEN_INFO pressure range is 0..=1024
            let win_pressure = if contact {
                (pressure.clamp(0.0, 1.0) * 1024.0).round() as u32
            } else {
                0
            };

            let pt = POINT {
                x: px.round() as i32,
                y: py.round() as i32,
            };

            let mut pti = POINTER_TYPE_INFO {
                r#type: PT_PEN,
                Anonymous: POINTER_TYPE_INFO_0 {
                    penInfo: POINTER_PEN_INFO {
                        pointerInfo: POINTER_INFO {
                            pointerType: PT_PEN,
                            pointerId: 0,
                            pointerFlags: flags,
                            ptPixelLocation: pt,
                            ptPixelLocationRaw: pt,
                            ..Default::default()
                        },
                        penFlags: pen_flags,
                        penMask: PEN_MASK_PRESSURE | PEN_MASK_ROTATION | PEN_MASK_TILT_X | PEN_MASK_TILT_Y,
                        pressure: win_pressure,
                        rotation: (twist.rem_euclid(360.0)).round() as u32,
                        tiltX: tilt_x.clamp(-90.0, 90.0).round() as i32,
                        tiltY: tilt_y.clamp(-90.0, 90.0).round() as i32,
                    },
                },
            };

            // If subpixel HIMETRIC device is active, populate ptHimetricLocationRaw for smooth curves
            if self.subpixel {
                let desktop = virtual_desktop_bounds();
                let hx = ((px - desktop.left as f64) * 10.0).round() as i32;
                let hy = ((py - desktop.top as f64) * 10.0).round() as i32;
                pti.Anonymous.penInfo.pointerInfo.ptHimetricLocation = POINT { x: hx, y: hy };
                pti.Anonymous.penInfo.pointerInfo.ptHimetricLocationRaw = POINT { x: hx, y: hy };
            }

            let ok = unsafe { inject(self.pen_device, &pti as *const _, 1).as_bool() };
            let err = if ok { 0 } else { unsafe { GetLastError().0 } };
            let _ = RECT::default();
            (ok, err)
        }

        #[allow(clippy::too_many_arguments)]
        pub fn inject_pen(
            &mut self,
            px: f64,
            py: f64,
            pressure: f32,
            tilt_x: f32,
            tilt_y: f32,
            twist: f32,
            in_range: bool,
            tip_down: bool,
            barrel: bool,
            eraser: bool,
        ) -> bool {
            if !self.is_available() {
                return false;
            }

            self.last_px = px;
            self.last_py = py;

            // Skip redundant out-of-range events: sending bare POINTER_FLAG_UPDATE while already
            // out-of-range causes Windows to reject with ERROR_INVALID_PARAMETER (87).
            if !in_range && !self.was_in_range && !self.was_in_contact {
                return true;
            }

            let cooldown_elapsed = self
                .last_recreate_at
                .map(|t| t.elapsed() >= RECREATE_COOLDOWN)
                .unwrap_or(true);

            // Detect display/resolution transitions (e.g. fullscreen game exit or monitor hotplug)
            let desktop = virtual_desktop_bounds();
            if (desktop.width != self.desktop_w || desktop.height != self.desktop_h) && cooldown_elapsed {
                self.recreate_devices("virtual desktop size changed");
            } else if self.pen_device.is_null() && cooldown_elapsed {
                self.recreate_devices("missing pen device handle");
            } else if self.needs_resync && cooldown_elapsed {
                self.recreate_devices("resync after transient injection error");
            }

            if !in_range && !self.was_in_range && !self.was_in_contact {
                return true;
            }

            let contact = in_range && tip_down;
            let (ok, err) = self.try_inject_once(
                px, py, pressure, tilt_x, tilt_y, twist, in_range, tip_down, barrel, eraser,
            );
            if ok {
                self.was_in_range = in_range;
                self.was_in_contact = contact;
                self.consecutive_failures = 0;
                self.needs_resync = false;
                return true;
            }

            // Do NOT update was_in_range / was_in_contact on failure; doing so desynchronizes our
            // state machine from win32k and causes subsequent DOWN/UPDATE calls to fail forever.
            self.consecutive_failures = self.consecutive_failures.saturating_add(1);
            if self.consecutive_failures == 1 || self.consecutive_failures % 50 == 0 {
                tracing::warn!(
                    err,
                    consecutive = self.consecutive_failures,
                    was_in_range = self.was_in_range,
                    was_in_contact = self.was_in_contact,
                    in_range,
                    tip_down,
                    "SyntheticPenClient: InjectSyntheticPointerInput failed"
                );
            }

            if err == ERROR_ACCESS_DENIED {
                // UIPI (elevated window focused) or secure desktop (UAC / lock screen).
                // Avoid recreating every frame while blocked, but resync once focus returns if
                // we had an active hover/contact that may have been left stuck.
                if self.was_in_range || self.was_in_contact {
                    self.needs_resync = true;
                }
                return false;
            }

            // Self-heal on state desync (ERROR_INVALID_PARAMETER = 87) or invalidated handle
            // after sleep / lock / fullscreen switch by recreating the synthetic pointer device
            // and retrying the sample once.
            let can_recreate = self
                .last_recreate_at
                .map(|t| t.elapsed() >= RECREATE_COOLDOWN)
                .unwrap_or(true);
            if can_recreate {
                self.recreate_devices(&format!("inject error {err}"));
                if !in_range && !self.was_in_range && !self.was_in_contact {
                    return true;
                }
                let (retry_ok, retry_err) = self.try_inject_once(
                    px, py, pressure, tilt_x, tilt_y, twist, in_range, tip_down, barrel, eraser,
                );
                if retry_ok {
                    self.was_in_range = in_range;
                    self.was_in_contact = contact;
                    self.consecutive_failures = 0;
                    self.needs_resync = false;
                    return true;
                } else {
                    tracing::warn!(
                        retry_err,
                        "SyntheticPenClient: retry after recreate failed"
                    );
                }
            }

            false
        }

        pub fn release_pen(&mut self) {
            if self.was_in_contact || self.was_in_range {
                let _ = self.inject_pen(
                    self.last_px,
                    self.last_py,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    false,
                    false,
                    false,
                    false,
                );
            }
        }
    }

    impl Drop for SyntheticPenClient {
        fn drop(&mut self) {
            self.release_pen();
            self.destroy_devices();
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct SyntheticPenClient;
    impl SyntheticPenClient {
        pub fn new() -> Self { Self }
        pub fn is_available(&self) -> bool { false }
        pub fn is_subpixel(&self) -> bool { false }
        pub fn on_desktop_changed(&mut self) {}
        pub fn reset_on_new_session(&mut self) {}
        #[allow(clippy::too_many_arguments)]
        pub fn inject_pen(&mut self, _: f64, _: f64, _: f32, _: f32, _: f32, _: f32, _: bool, _: bool, _: bool, _: bool) -> bool { false }
        pub fn release_pen(&mut self) {}
    }
}

pub use imp::SyntheticPenClient;
