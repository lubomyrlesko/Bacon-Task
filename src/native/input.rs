use crate::{
    playback::Output,
    sequence::{Action, Button, Screen},
};
use std::mem::size_of;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub(super) const TAG: usize = 0x4241_434F_4E54_534B;

pub(super) struct WindowsInput;

fn packet(action: Action, screen: Screen, cleanup: bool) -> INPUT {
    if let Action::Key {
        vk,
        scan,
        extended,
        down,
    } = action
    {
        let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        let use_scan = scan != 0 && vk != VK_PAUSE && vk != VK_PACKET;
        if use_scan {
            flags |= KEYEVENTF_SCANCODE;
        }
        if vk == VK_PACKET {
            flags |= KEYEVENTF_UNICODE;
        }
        return INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: if use_scan || vk == VK_PACKET { 0 } else { vk },
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: TAG,
                },
            },
        };
    }
    let (x, y, button, data) = match action {
        Action::Move { x, y } => (x, y, 0, 0),
        Action::Wheel {
            x,
            y,
            horizontal,
            delta,
        } => (
            x,
            y,
            if horizontal {
                MOUSEEVENTF_HWHEEL
            } else {
                MOUSEEVENTF_WHEEL
            },
            delta as u32,
        ),
        Action::Button { x, y, button, down } => {
            let (on, off, data) = match button {
                Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
                Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
                Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
                Button::X1 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
                Button::X2 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
            };
            (x, y, if down { on } else { off }, data)
        }
        _ => unreachable!(),
    };
    let (dx, dy) = screen.absolute(x, y);
    let move_flags = if cleanup {
        0
    } else {
        MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK | MOUSEEVENTF_MOVE
    };
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data,
                dwFlags: move_flags | button,
                time: 0,
                dwExtraInfo: TAG,
            },
        },
    }
}

impl Output for WindowsInput {
    fn send(&mut self, action: Action, desktop: Screen, cleanup: bool) -> Result<(), String> {
        let packet = packet(action, desktop, cleanup);
        // SAFETY: One fully initialized input with matching tagged union and ABI size.
        if unsafe { SendInput(1, &packet, size_of::<INPUT>() as i32) } != 1 {
            return Err(
                "Windows blocked input. Check target permissions and release held keys.".into(),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_wheel_virtual_coordinates_and_ownership_tag() {
        let screen = Screen {
            x: -400,
            y: -200,
            width: 800,
            height: 400,
        };
        let p = packet(
            Action::Wheel {
                x: 399,
                y: -200,
                horizontal: true,
                delta: -120,
            },
            screen,
            false,
        );
        assert_eq!(p.r#type, INPUT_MOUSE);
        // SAFETY: The type was checked before accessing the corresponding union member.
        let m = unsafe { p.Anonymous.mi };
        assert_eq!((m.dx, m.dy), (65535, 0));
        assert_eq!(m.mouseData as i32, -120);
        assert_eq!(
            m.dwFlags,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK | MOUSEEVENTF_HWHEEL
        );
        assert_eq!(m.dwExtraInfo, TAG);
    }
    #[test]
    fn unicode_packet_uses_the_entire_code_unit() {
        for down in [true, false] {
            let p = packet(
                Action::Key {
                    vk: VK_PACKET,
                    scan: 0x20ac,
                    extended: false,
                    down,
                },
                Screen::default(),
                false,
            );
            assert_eq!(p.r#type, INPUT_KEYBOARD);
            // SAFETY: INPUT_KEYBOARD selects ki.
            let k = unsafe { p.Anonymous.ki };
            assert_eq!((k.wVk, k.wScan, k.dwExtraInfo), (0, 0x20ac, TAG));
            assert_eq!(
                k.dwFlags,
                KEYEVENTF_UNICODE | if down { 0 } else { KEYEVENTF_KEYUP }
            );
        }
    }
    #[test]
    fn extended_key_up_uses_scan_code() {
        let p = packet(
            Action::Key {
                vk: 0xa3,
                scan: 29,
                extended: true,
                down: false,
            },
            Screen::default(),
            true,
        );
        assert_eq!(p.r#type, INPUT_KEYBOARD);
        // SAFETY: INPUT_KEYBOARD selects ki.
        let k = unsafe { p.Anonymous.ki };
        assert_eq!(
            k.dwFlags,
            KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP | KEYEVENTF_SCANCODE
        );
        assert_eq!((k.wVk, k.wScan, k.dwExtraInfo), (0, 29, TAG));
    }
    #[test]
    fn release_does_not_move_pointer() {
        let p = packet(
            Action::Button {
                x: 10,
                y: 15,
                button: Button::X2,
                down: false,
            },
            Screen::default(),
            true,
        );
        assert_eq!(p.r#type, INPUT_MOUSE);
        // SAFETY: INPUT_MOUSE selects mi.
        let m = unsafe { p.Anonymous.mi };
        assert_eq!((m.dwFlags, m.mouseData), (MOUSEEVENTF_XUP, 2));
    }
}
