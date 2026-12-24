//! Physical mouse recording using the Windows background Raw Input API.
//! The registration is active only during an explicit recording session.
use super::last_error;
use crate::sequence::{Action, Button};
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT},
    UI::{Input::*, WindowsAndMessaging::GetCursorPos},
};

const GENERIC_DESKTOP: u16 = 0x01;
const MOUSE: u16 = 0x02;
const DEVICE_SIZE: u32 = size_of::<RAWINPUTDEVICE>() as u32;

fn mouse_registration() -> Result<Option<RAWINPUTDEVICE>, String> {
    let mut count = 0;
    // SAFETY: A null buffer requests the number of registered devices.
    if unsafe { GetRegisteredRawInputDevices(null_mut(), &mut count, DEVICE_SIZE) } == u32::MAX {
        return Err(last_error());
    }
    if count == 0 {
        return Ok(None);
    }
    let mut devices = vec![RAWINPUTDEVICE::default(); count as usize];
    // SAFETY: The buffer has space for count initialized entries.
    let actual = unsafe {
        GetRegisteredRawInputDevices(devices.as_mut_ptr(), &mut count, DEVICE_SIZE)
    };
    if actual == u32::MAX {
        return Err(last_error());
    }
    devices.truncate(actual as usize);
    Ok(devices
        .into_iter()
        .find(|d| d.usUsagePage == GENERIC_DESKTOP && d.usUsage == MOUSE))
}

fn register(device: RAWINPUTDEVICE) -> Result<(), String> {
    // SAFETY: The descriptor lives for the synchronous registration call.
    if unsafe { RegisterRawInputDevices(&device, 1, DEVICE_SIZE) } == 0 {
        return Err(last_error());
    }
    Ok(())
}

pub(super) struct RawMouse {
    target: HWND,
    previous: Option<RAWINPUTDEVICE>,
}
impl RawMouse {
    pub(super) fn start(target: HWND) -> Result<Self, String> {
        if target.is_null() {
            return Err("The input message window could not be created.".into());
        }
        let previous = mouse_registration()?;
        register(Self::descriptor(target))?;
        Ok(Self { target, previous })
    }

    fn descriptor(target: HWND) -> RAWINPUTDEVICE {
        RAWINPUTDEVICE {
            usUsagePage: GENERIC_DESKTOP,
            usUsage: MOUSE,
            // INPUTSINK delivers device packets while another window has focus.
            // Do not suppress legacy input or change other applications.
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: target,
        }
    }

    pub(super) fn accepts(&self, hwnd: HWND) -> bool {
        self.target == hwnd
    }

    pub(super) fn ensure_registered(&mut self) -> Result<(), String> {
        // Raw mouse registration is process-wide. The GUI toolkit may change
        // its own registration; retain that state to restore after recording.
        let current = mouse_registration()?;
        if !current.is_some_and(|d| d.hwndTarget == self.target && d.dwFlags == RIDEV_INPUTSINK) {
            register(Self::descriptor(self.target))?;
            self.previous = current;
        }
        Ok(())
    }
}
impl Drop for RawMouse {
    fn drop(&mut self) {
        // Do not override a registration already changed by another part of
        // our process. Otherwise restore exactly what was present beforehand.
        if !matches!(
            mouse_registration(),
            Ok(Some(d)) if d.hwndTarget != self.target
        ) {
            let removed = RAWINPUTDEVICE {
                dwFlags: RIDEV_REMOVE,
                ..Self::descriptor(null_mut())
            };
            if register(self.previous.unwrap_or(removed)).is_err() {
                let _ = register(removed);
            }
        }
    }
}

pub(super) struct Packet {
    pub point: POINT,
    moved: bool,
    button_flags: u16,
    button_data: i16,
}

impl Packet {
    pub(super) fn read(lparam: LPARAM) -> Result<Option<Self>, String> {
        let mut input = RAWINPUT::default();
        let mut size = size_of::<RAWINPUT>() as u32;
        // SAFETY: Windows supplies the input handle in WM_INPUT. The buffer
        // is properly aligned, initialized and large enough for a mouse packet.
        let bytes = unsafe {
            GetRawInputData(
                lparam as HRAWINPUT,
                RID_INPUT,
                (&mut input as *mut RAWINPUT).cast(),
                &mut size,
                size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        if bytes == u32::MAX {
            return Err(last_error());
        }
        if bytes < size_of::<RAWINPUTHEADER>() as u32 {
            return Err("Truncated raw input header.".into());
        }
        if input.header.dwType != RIM_TYPEMOUSE {
            return Ok(None);
        }
        if bytes < (size_of::<RAWINPUTHEADER>() + size_of::<RAWMOUSE>()) as u32 {
            return Err("Truncated raw mouse packet.".into());
        }
        // SAFETY: The type and size of the initialized union were checked above.
        let mouse = unsafe { input.data.mouse };
        let buttons = unsafe { mouse.Anonymous.Anonymous };
        let mut point = POINT::default();
        // SAFETY: The position is initialized by Windows on success.
        if unsafe { GetCursorPos(&mut point) } == 0 {
            return Err(last_error());
        }
        Ok(Some(Self {
            point,
            moved: mouse.lLastX != 0
                || mouse.lLastY != 0
                || mouse.usFlags & MOUSE_MOVE_ABSOLUTE != 0,
            button_flags: buttons.usButtonFlags,
            button_data: buttons.usButtonData as i16,
        }))
    }

    pub(super) fn actions(&self, mut emit: impl FnMut(Action)) {
        let POINT { x, y } = self.point;
        if self.moved {
            emit(Action::Move { x, y });
        }
        // Win32 RAWMOUSE.usButtonFlags contains a bit per button edge.
        // Translate both edges independently, even if a packet contains more
        // than one button transition.
        for (button, down, up) in [
            (Button::Left, 0x0001, 0x0002),
            (Button::Right, 0x0004, 0x0008),
            (Button::Middle, 0x0010, 0x0020),
            (Button::X1, 0x0040, 0x0080),
            (Button::X2, 0x0100, 0x0200),
        ] {
            for (flag, down) in [(down, true), (up, false)] {
                if self.button_flags & flag != 0 {
                    emit(Action::Button { x, y, button, down });
                }
            }
        }
        for (flag, horizontal) in [(0x0400, false), (0x0800, true)] {
            if self.button_flags & flag != 0 && self.button_data != 0 {
                emit(Action::Wheel {
                    x,
                    y,
                    horizontal,
                    delta: self.button_data,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_mouse_keeps_movement_all_button_edges_and_signed_wheels() {
        let mut actions = Vec::new();
        let mut packet = Packet {
            point: POINT { x: -250, y: 120 },
            moved: true,
            button_flags: 0x03ff,
            button_data: 0,
        };
        packet.actions(|a| actions.push(a));
        assert_eq!(actions[0], Action::Move { x: -250, y: 120 });
        assert_eq!(actions.len(), 11);
        for (i, button) in [
            Button::Left,
            Button::Right,
            Button::Middle,
            Button::X1,
            Button::X2,
        ]
        .into_iter()
        .enumerate()
        {
            for (edge, down) in [(0, true), (1, false)] {
                assert_eq!(
                    actions[1 + i * 2 + edge],
                    Action::Button {
                        x: -250,
                        y: 120,
                        button,
                        down
                    }
                );
            }
        }
        actions.clear();
        packet.moved = false;
        packet.button_flags = 0x0400;
        packet.button_data = -120;
        packet.actions(|a| actions.push(a));
        packet.button_flags = 0x0800;
        packet.actions(|a| actions.push(a));
        assert_eq!(
            actions,
            vec![
                Action::Wheel {
                    x: -250,
                    y: 120,
                    horizontal: false,
                    delta: -120
                },
                Action::Wheel {
                    x: -250,
                    y: 120,
                    horizontal: true,
                    delta: -120
                }
            ]
        );
    }

    #[test]
    #[ignore = "Registers a private, invisible Win32 window for raw input"]
    fn raw_mouse_restores_previous_registration_on_stop() {
        use windows_sys::{
            Win32::UI::WindowsAndMessaging::*,
            core::w,
        };

        let previous = mouse_registration().unwrap();
        // SAFETY: Create and destroy a private window on this test thread;
        // it is invisible and never takes focus or generates input.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                w!("Bacon Task Raw Input test"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        {
            let mut raw = RawMouse::start(hwnd).unwrap();
            assert!(raw.accepts(hwnd));
            let registered = mouse_registration().unwrap().unwrap();
            assert_eq!(registered.hwndTarget, hwnd);
            assert_eq!(registered.dwFlags, RIDEV_INPUTSINK);
            raw.ensure_registered().unwrap();
        }
        let restored = mouse_registration().unwrap();
        // SAFETY: The registration has been restored; this test owns the window.
        unsafe {
            DestroyWindow(hwnd);
        }
        assert_eq!(
            restored.map(|d| (d.hwndTarget, d.dwFlags)),
            previous.map(|d| (d.hwndTarget, d.dwFlags))
        );
    }

    #[test]
    fn raw_mouse_registration_uses_background_delivery_without_disabling_legacy_input() {
        let device = RawMouse::descriptor(null_mut());
        assert_eq!((device.usUsagePage, device.usUsage), (0x01, 0x02));
        assert_eq!(device.dwFlags, RIDEV_INPUTSINK);
        assert!(device.hwndTarget.is_null());
    }
}
