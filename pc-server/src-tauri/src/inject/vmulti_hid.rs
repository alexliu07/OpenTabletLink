//! Optional Kernel Virtual HID Driver Client (`vmulti.sys`).
//!
//! If `vmulti.sys` (`HID\VID_00FF&PID_BACC` or `VID_00FE&PID_AAFE`) is already installed on the
//! Windows host, this backend locates its vendor message interface (`UsagePage 0xFF00, Usage 0x02`)
//! and writes 64-byte HID Output Reports that `vmulti.sys` reflects as Report ID `0x05` Digitizer Pen
//! reports (8-bit pressure `0..255`, int8 tilt, 15-bit X/Y `0..32767`).

#[cfg(windows)]
mod imp {
    use windows::core::PCWSTR;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
        SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE,
        DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    };
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
        HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, PHIDP_PREPARSED_DATA,
    };
    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    const VMULTI_VID_PID: [(u16, u16); 2] = [(0x00FF, 0xBACC), (0x00FE, 0xAAFE)];
    const VENDOR_USAGE_PAGE: u16 = 0xFF00;
    const VENDOR_MSG_USAGE: u16 = 0x0002;
    const REPORT_ID_VENDOR_MSG: u8 = 0x10;
    const REPORT_ID_DIGITIZER: u8 = 0x05;

    pub struct VhidClient {
        handle: HANDLE,
        last_x: f32,
        last_y: f32,
    }

    unsafe impl Send for VhidClient {}

    impl VhidClient {
        pub fn new() -> Self {
            let handle = open_vmulti_message_interface().unwrap_or(INVALID_HANDLE_VALUE);
            if handle != INVALID_HANDLE_VALUE {
                tracing::info!("VhidClient: connected to vmulti.sys HID message interface");
            }
            Self {
                handle,
                last_x: 0.0,
                last_y: 0.0,
            }
        }

        pub fn is_available(&self) -> bool {
            self.handle != INVALID_HANDLE_VALUE && !self.handle.is_invalid()
        }

        pub fn reconnect(&mut self) {
            self.close();
            self.handle = open_vmulti_message_interface().unwrap_or(INVALID_HANDLE_VALUE);
        }

        fn close(&mut self) {
            if self.is_available() {
                unsafe {
                    let _ = CloseHandle(self.handle);
                }
                self.handle = INVALID_HANDLE_VALUE;
            }
        }

        #[allow(clippy::too_many_arguments)]
        pub fn inject_pen(
            &mut self,
            nx: f32,
            ny: f32,
            pressure: f32,
            tilt_x: f32,
            tilt_y: f32,
            in_range: bool,
            tip_down: bool,
            barrel: bool,
            eraser: bool,
        ) -> bool {
            if !self.is_available() {
                return false;
            }
            self.last_x = nx;
            self.last_y = ny;

            // Matches decoded vmulti.sys Report ID 0x05 layout:
            // bit0=TipSwitch, bit1=Barrel, bit2=Invert, bit3=Eraser, bit5=InRange
            let mut status = 0u8;
            if in_range && tip_down {
                status |= 1 << 0;
            }
            if barrel {
                status |= 1 << 1;
            }
            if eraser {
                status |= (1 << 2) | (1 << 3);
            }
            if in_range {
                status |= 1 << 5;
            }

            let x15 = (nx.clamp(0.0, 1.0) * 32767.0).round() as u16;
            let y15 = (ny.clamp(0.0, 1.0) * 32767.0).round() as u16;
            let press8 = if in_range && tip_down {
                (pressure.clamp(0.0, 1.0) * 255.0).round() as u8
            } else {
                0
            };
            let tx = tilt_x.clamp(-127.0, 127.0).round() as i8;
            let ty = tilt_y.clamp(-127.0, 127.0).round() as i8;

            // 65-byte buffer: [0]=Vendor Report ID (0x10), [1]=vmulti header/id, [2]=Report ID 0x05, payload...
            let mut buf = [0u8; 65];
            buf[0] = REPORT_ID_VENDOR_MSG;
            buf[1] = 0x56; // 'V' vmulti marker
            buf[2] = 0x09; // payload length
            buf[3] = REPORT_ID_DIGITIZER;
            buf[4] = status;
            buf[5] = press8;
            buf[6] = tx as u8;
            buf[7] = ty as u8;
            buf[8..10].copy_from_slice(&x15.to_le_bytes());
            buf[10..12].copy_from_slice(&y15.to_le_bytes());

            let mut written = 0u32;
            unsafe { WriteFile(self.handle, Some(&buf), Some(&mut written), None).is_ok() }
        }

        pub fn release_pen(&mut self) {
            if self.is_available() {
                let _ = self.inject_pen(self.last_x, self.last_y, 0.0, 0.0, 0.0, false, false, false, false);
            }
        }
    }

    impl Drop for VhidClient {
        fn drop(&mut self) {
            self.release_pen();
            self.close();
        }
    }

    fn open_vmulti_message_interface() -> Option<HANDLE> {
        unsafe {
            let hid_guid = HidD_GetHidGuid();
            let dev_info = SetupDiGetClassDevsW(
                Some(&hid_guid),
                PCWSTR::null(),
                None,
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
            .ok()?;

            let mut index = 0u32;
            let mut iface_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };

            let mut found = None;
            while SetupDiEnumDeviceInterfaces(dev_info, None, &hid_guid, index, &mut iface_data)
                .is_ok()
            {
                index += 1;
                let mut required = 0u32;
                let _ = SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &iface_data,
                    None,
                    0,
                    Some(&mut required),
                    None,
                );
                if required == 0 {
                    continue;
                }
                let mut detail_buf = vec![0u8; required as usize];
                let detail_ptr = detail_buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
                (*detail_ptr).cbSize =
                    std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;

                if SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &iface_data,
                    Some(detail_ptr),
                    required,
                    None,
                    None,
                )
                .is_err()
                {
                    continue;
                }

                let path_ptr = &(*detail_ptr).DevicePath as *const u16;
                let Ok(handle) = CreateFileW(
                    PCWSTR(path_ptr),
                    (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    None,
                ) else {
                    continue;
                };

                let mut attrs = HIDD_ATTRIBUTES {
                    Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
                    ..Default::default()
                };
                if HidD_GetAttributes(handle, &mut attrs).as_bool()
                    && VMULTI_VID_PID.contains(&(attrs.VendorID, attrs.ProductID))
                {
                    let mut preparsed = PHIDP_PREPARSED_DATA::default();
                    if HidD_GetPreparsedData(handle, &mut preparsed).as_bool() {
                        let mut caps = HIDP_CAPS::default();
                        let ok = HidP_GetCaps(preparsed, &mut caps).is_ok()
                            && caps.UsagePage == VENDOR_USAGE_PAGE
                            && caps.Usage == VENDOR_MSG_USAGE;
                        let _ = HidD_FreePreparsedData(preparsed);
                        if ok {
                            found = Some(handle);
                            break;
                        }
                    }
                }
                let _ = CloseHandle(handle);
            }

            let _ = SetupDiDestroyDeviceInfoList(dev_info);
            found
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub struct VhidClient;
    impl VhidClient {
        pub fn new() -> Self { Self }
        pub fn is_available(&self) -> bool { false }
        pub fn reconnect(&mut self) {}
        #[allow(clippy::too_many_arguments)]
        pub fn inject_pen(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: bool, _: bool, _: bool, _: bool) -> bool { false }
        pub fn release_pen(&mut self) {}
    }
}

pub use imp::VhidClient;
