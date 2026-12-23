use super::*;
use crate::{
    playback::Output,
    sequence::{Action, Block, Button},
};
use x11rb::protocol::xtest::ConnectionExt as _;

// .bacon v1 always stores Windows VK and set-1 scan codes, never an X keycode.
// Resolve the primary keysym using the server keymap for this session.
const KEYS: &[(u32, u16, u16, bool)] = &[
    (0x31, 0x31, 0x2, false),
    (0x32, 0x32, 0x3, false),
    (0x33, 0x33, 0x4, false),
    (0x34, 0x34, 0x5, false),
    (0x35, 0x35, 0x6, false),
    (0x36, 0x36, 0x7, false),
    (0x37, 0x37, 0x8, false),
    (0x38, 0x38, 0x9, false),
    (0x39, 0x39, 0xa, false),
    (0x30, 0x30, 0xb, false),
    (0x71, 0x51, 0x10, false),
    (0x77, 0x57, 0x11, false),
    (0x65, 0x45, 0x12, false),
    (0x72, 0x52, 0x13, false),
    (0x74, 0x54, 0x14, false),
    (0x79, 0x59, 0x15, false),
    (0x75, 0x55, 0x16, false),
    (0x69, 0x49, 0x17, false),
    (0x6f, 0x4f, 0x18, false),
    (0x70, 0x50, 0x19, false),
    (0x61, 0x41, 0x1e, false),
    (0x73, 0x53, 0x1f, false),
    (0x64, 0x44, 0x20, false),
    (0x66, 0x46, 0x21, false),
    (0x67, 0x47, 0x22, false),
    (0x68, 0x48, 0x23, false),
    (0x6a, 0x4a, 0x24, false),
    (0x6b, 0x4b, 0x25, false),
    (0x6c, 0x4c, 0x26, false),
    (0x7a, 0x5a, 0x2c, false),
    (0x78, 0x58, 0x2d, false),
    (0x63, 0x43, 0x2e, false),
    (0x76, 0x56, 0x2f, false),
    (0x62, 0x42, 0x30, false),
    (0x6e, 0x4e, 0x31, false),
    (0x6d, 0x4d, 0x32, false),
    (0x2d, 0xbd, 0xc, false),
    (0x3d, 0xbb, 0xd, false),
    (0x5b, 0xdb, 0x1a, false),
    (0x5d, 0xdd, 0x1b, false),
    (0x3b, 0xba, 0x27, false),
    (0x27, 0xde, 0x28, false),
    (0x60, 0xc0, 0x29, false),
    (0x5c, 0xdc, 0x2b, false),
    (0x2c, 0xbc, 0x33, false),
    (0x2e, 0xbe, 0x34, false),
    (0x2f, 0xbf, 0x35, false),
    (0x20, 0x20, 0x39, false),
    (0xff1b, 0x1b, 0x1, false),
    (0xff08, 0x8, 0xe, false),
    (0xff09, 0x9, 0xf, false),
    (0xff0d, 0xd, 0x1c, false),
    (0xffe1, 0xa0, 0x2a, false),
    (0xffe2, 0xa1, 0x36, false),
    (0xffe3, 0xa2, 0x1d, false),
    (0xffe4, 0xa3, 0x1d, true),
    (0xffe9, 0xa4, 0x38, false),
    (0xffea, 0xa5, 0x38, true),
    (0xffeb, 0x5b, 0x5b, true),
    (0xffec, 0x5c, 0x5c, true),
    (0xffe5, 0x14, 0x3a, false),
    (0xff7f, 0x90, 0x45, true),
    (0xff14, 0x91, 0x46, false),
    (0xff50, 0x24, 0x47, true),
    (0xff51, 0x25, 0x4b, true),
    (0xff52, 0x26, 0x48, true),
    (0xff53, 0x27, 0x4d, true),
    (0xff54, 0x28, 0x50, true),
    (0xff55, 0x21, 0x49, true),
    (0xff56, 0x22, 0x51, true),
    (0xff57, 0x23, 0x4f, true),
    (0xff63, 0x2d, 0x52, true),
    (0xffff, 0x2e, 0x53, true),
    (0xff8d, 0xd, 0x1c, true),
    (0xffaa, 0x6a, 0x37, false),
    (0xffab, 0x6b, 0x4e, false),
    (0xffad, 0x6d, 0x4a, false),
    (0xffaf, 0x6f, 0x35, true),
    (0xff9e, 0x60, 0x52, false),
    (0xff9c, 0x61, 0x4f, false),
    (0xff99, 0x62, 0x50, false),
    (0xff9b, 0x63, 0x51, false),
    (0xff96, 0x64, 0x4b, false),
    (0xff9d, 0x65, 0x4c, false),
    (0xff98, 0x66, 0x4d, false),
    (0xff95, 0x67, 0x47, false),
    (0xff97, 0x68, 0x48, false),
    (0xff9a, 0x69, 0x49, false),
    (0xff9f, 0x6e, 0x53, false),
    (0xffbe, 0x70, 0x3b, false),
    (0xffbf, 0x71, 0x3c, false),
    (0xffc0, 0x72, 0x3d, false),
    (0xffc1, 0x73, 0x3e, false),
    (0xffc2, 0x74, 0x3f, false),
    (0xffc3, 0x75, 0x40, false),
    (0xffc4, 0x76, 0x41, false),
    (0xffc5, 0x77, 0x42, false),
    (0xffc6, 0x78, 0x43, false),
    (0xffc7, 0x79, 0x44, false),
    (0xffc8, 0x7a, 0x57, false),
    (0xffc9, 0x7b, 0x58, false),
    (0xffca, 0x7c, 0x64, false),
    (0xffcb, 0x7d, 0x65, false),
    (0xffcc, 0x7e, 0x66, false),
    (0xffcd, 0x7f, 0x67, false),
    (0xffce, 0x80, 0x68, false),
    (0xffcf, 0x81, 0x69, false),
    (0xffd0, 0x82, 0x6a, false),
    (0xffd1, 0x83, 0x6b, false),
    (0xffd2, 0x84, 0x6c, false),
    (0xffd3, 0x85, 0x6d, false),
    (0xffd4, 0x86, 0x6e, false),
    (0xffd5, 0x87, 0x76, false),
];
#[derive(Clone, Default)]
pub(super) struct Keys(Vec<(u8, u16, u16, bool)>);
impl Keys {
    pub fn read(c: &RustConnection) -> ResultX<Self> {
        let first = c.setup().min_keycode;
        let map = c
            .get_keyboard_mapping(first, c.setup().max_keycode - first + 1)?
            .reply()?;
        let mut keys = vec![];
        for (i, row) in map
            .keysyms
            .chunks(map.keysyms_per_keycode.into())
            .enumerate()
        {
            let sym = match row[0] {
                0xfe03 => 0xffea,
                s => s,
            };
            if let Some(&(_, vk, scan, ext)) = KEYS.iter().find(|k| k.0 == sym) {
                keys.push((first + i as u8, vk, scan, ext));
            }
        }
        Ok(Self(keys))
    }
    pub fn code(&self, vk: u16, scan: u16, ext: bool) -> Result<u8, String> {
        let vk = match (vk, ext, scan) {
            (16, _, 42) => 160,
            (16, _, 54) => 161,
            (17, false, _) => 162,
            (17, true, _) => 163,
            (18, false, _) => 164,
            (18, true, _) => 165,
            _ => vk,
        };
        self.0
            .iter()
            .find(|&&(_, v, s, e)| v == vk && (scan == 0 || scan == s) && e == ext)
            .map(|k| k.0)
            .ok_or_else(|| {
                format!(
                    "Cannot safely map Windows key VK {vk:#x}, scan {scan:#x} on this X11 layout."
                )
            })
    }
    pub fn action(&self, code: u8, down: bool) -> Result<Action, String> {
        let &(_, vk, scan, extended) = self.0.iter().find(|k| k.0 == code).ok_or_else(|| {
            format!("X11 key {code} cannot be saved in .bacon v1. Recording stopped.")
        })?;
        Ok(Action::Key {
            vk,
            scan,
            extended,
            down,
        })
    }
}
const BUTTONS: [(u8, Button); 5] = [
    (1, Button::Left),
    (2, Button::Middle),
    (3, Button::Right),
    (8, Button::X1),
    (9, Button::X2),
];
pub fn pointer(n: u32, down: bool, x: i32, y: i32) -> Option<Action> {
    match n {
        0 => Some(Action::Move { x, y }),
        4..=7 => down.then_some(Action::Wheel {
            x,
            y,
            horizontal: n >= 6,
            delta: if matches!(n, 4 | 7) { 120 } else { -120 },
        }),
        _ => BUTTONS
            .iter()
            .find(|b| u32::from(b.0) == n)
            .map(|&(_, button)| Action::Button { x, y, button, down }),
    }
}

pub struct Input {
    c: RustConnection,
    root: u32,
    keys: Keys,
    screen: Screen,
}
impl Input {
    pub fn prepare(keys: Keys, reserved: &[u8], blocks: &[Block]) -> ResultX<Self> {
        let (c, root) = connect()?;
        c.xtest_get_version(2, 2)?.reply()?;
        let screen = screens(&c, root)?.0;
        if screen.width > 32768 || screen.height > 32768 {
            return Err("XTEST desktop exceeds coordinate range".into());
        }
        for t in blocks.iter().filter_map(Block::track) {
            for e in &t.events {
                match e.action {
                    Action::Key {
                        vk, scan, extended, ..
                    } => {
                        if reserved.contains(&keys.code(vk, scan, extended)?) {
                            return Err("Macro contains a Bacon Task control key. Change the shortcut first.".into());
                        }
                    }
                    Action::Wheel { delta, .. } if delta % 120 != 0 => {
                        return Err("X11 cannot reproduce fractional wheel steps.".into());
                    }
                    _ => {}
                }
            }
        }
        Ok(Self {
            c,
            root,
            screen,
            keys,
        })
    }
    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> ResultX<()> {
        self.c
            .xtest_fake_input(kind, detail, 0, self.root, x, y, 0)?
            .check()?;
        Ok(())
    }
    fn emit(&self, a: Action, d: Screen, cleanup: bool) -> ResultX<()> {
        if let Action::Key {
            vk,
            scan,
            extended,
            down,
        } = a
        {
            return self.fake(
                if down {
                    KEY_PRESS_EVENT
                } else {
                    KEY_RELEASE_EVENT
                },
                self.keys.code(vk, scan, extended)?,
                0,
                0,
            );
        }
        if !cleanup {
            let (x, y) = match a {
                Action::Move { x, y }
                | Action::Button { x, y, .. }
                | Action::Wheel { x, y, .. } => (x, y),
                _ => unreachable!(),
            };
            let scale = |v: i32, origin: i32, n: i32, target: i32| {
                (((i64::from(v) - i64::from(origin)) * 2 + 1) * i64::from(target)
                    / (2 * i64::from(n))) as i16
            };
            self.fake(
                MOTION_NOTIFY_EVENT,
                0,
                scale(x, d.x, d.width, self.screen.width),
                scale(y, d.y, d.height, self.screen.height),
            )?;
        }
        match a {
            Action::Button { button, down, .. } => self.fake(
                if down {
                    BUTTON_PRESS_EVENT
                } else {
                    BUTTON_RELEASE_EVENT
                },
                BUTTONS.iter().find(|b| b.1 == button).unwrap().0,
                0,
                0,
            )?,
            Action::Wheel {
                horizontal, delta, ..
            } => {
                let n = match (horizontal, delta > 0) {
                    (false, true) => 4,
                    (false, false) => 5,
                    (true, true) => 7,
                    (true, false) => 6,
                };
                for _ in 0..delta.unsigned_abs() / 120 {
                    self.fake(BUTTON_PRESS_EVENT, n, 0, 0)?;
                    if let Err(e) = self.fake(BUTTON_RELEASE_EVENT, n, 0, 0) {
                        let _ = self.fake(BUTTON_RELEASE_EVENT, n, 0, 0);
                        return Err(e);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}
impl Output for Input {
    fn send(&mut self, a: Action, d: Screen, cleanup: bool) -> Result<(), String> {
        self.emit(a, d, cleanup).map_err(|e| e.to_string())
    }
}

#[test]
fn mappings() {
    let keys = Keys(vec![(38, 65, 30, false), (105, 163, 29, true)]);
    assert_eq!(keys.code(65, 30, false), Ok(38));
    assert_eq!(keys.code(17, 29, true), Ok(105));
    assert!(keys.code(65, 31, false).is_err());
    assert!(keys.code(0xe7, 65, false).is_err());
    assert!(matches!(
        pointer(6, true, 1, 2),
        Some(Action::Wheel {
            horizontal: true,
            delta: -120,
            ..
        })
    ));
    assert!(pointer(4, false, 0, 0).is_none());
}
