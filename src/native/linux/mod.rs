pub mod hooks;
mod input;
mod tray;
use crate::sequence::Screen;
use std::{path::PathBuf, process::Command};
use x11rb::{
    connection::Connection,
    protocol::{randr::ConnectionExt as _, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

type ResultX<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn connect() -> ResultX<(RustConnection, u32)> {
    let (c, i) = x11rb::connect(None)?;
    let root = c.setup().roots[i].root;
    Ok((c, root))
}
fn atom(c: &RustConnection, n: &str) -> ResultX<u32> {
    Ok(c.intern_atom(false, n.as_bytes())?.reply()?.atom)
}
pub fn supported_session() -> bool {
    let kind = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    if kind != "wayland"
        && (kind == "x11" || std::env::var_os("WAYLAND_DISPLAY").is_none())
        && connect().is_ok()
    {
        return true;
    }
    let msg = "Bacon Task requires X11. Log out, select your account, use the gear icon to choose Zorin Desktop on Xorg, then sign in again.";
    eprintln!("{msg}");
    if Command::new("zenity")
        .args(["--error", "--title=Bacon Task", "--text", msg])
        .status()
        .is_err()
    {
        let _ = Command::new("notify-send")
            .args(["Bacon Task", msg])
            .status();
    }
    false
}
pub fn file_dialog(_: Window, save: bool) -> Result<Option<PathBuf>, String> {
    use std::os::unix::ffi::OsStringExt;
    let mut cmd = Command::new("zenity");
    cmd.args([
        "--file-selection",
        "--title=Bacon Task",
        "--file-filter=Bacon Task | *.bacon",
    ]);
    if save {
        cmd.args(["--save", "--confirm-overwrite", "--filename=Untitled.bacon"]);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Cannot open Zenity file chooser: {e}"))?;
    if out.status.code() == Some(1) {
        return Ok(None);
    }
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let mut bytes = out.stdout;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    let mut path = PathBuf::from(std::ffi::OsString::from_vec(bytes));
    if !path.is_absolute() {
        return Err("Invalid file path".into());
    }
    if save && path.extension().is_none_or(|x| x != "bacon") {
        path.as_mut_os_string().push(".bacon");
        if path.exists() {
            return Err("File exists. Select the full .bacon name to confirm replacement.".into());
        }
    }
    Ok(Some(path))
}

fn screens(c: &RustConnection, root: u32) -> ResultX<(Screen, Vec<Screen>)> {
    let g = c.get_geometry(root)?.reply()?;
    let desktop = Screen {
        x: 0,
        y: 0,
        width: g.width.into(),
        height: g.height.into(),
    };
    let mut list = vec![];
    if let Ok(cookie) = c.randr_get_monitors(root, true)
        && let Ok(reply) = cookie.reply()
    {
        for m in reply.monitors {
            list.push(Screen {
                x: m.x.into(),
                y: m.y.into(),
                width: m.width.into(),
                height: m.height.into(),
            });
        }
    }
    if list.is_empty() {
        list.push(desktop)
    }
    list.sort_by_key(|s| (s.x, s.y));
    Ok((desktop, list))
}
pub fn layout() -> (Screen, Vec<Screen>) {
    connect()
        .and_then(|(c, r)| screens(&c, r))
        .unwrap_or_default()
}

#[derive(Clone, Copy)]
pub struct Window(pub u32);
impl Window {
    pub fn position(self) -> Option<[i32; 2]> {
        let (c, r) = connect().ok()?;
        let p = c
            .translate_coordinates(self.0, r, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        Some([p.dst_x.into(), p.dst_y.into()])
    }
    pub fn restore_position(self, [x, y]: [i32; 2]) {
        if let Ok((c, r)) = connect()
            && let Ok((_, ms)) = screens(&c, r)
            && ms.iter().any(|m| m.contains(x, y))
        {
            let _ = c.configure_window(self.0, &ConfigureWindowAux::new().x(x).y(y));
            let _ = c.flush();
        }
    }
    pub fn is_visible(self) -> bool {
        connect()
            .and_then(|(c, _)| {
                Ok(c.get_window_attributes(self.0)?.reply()?.map_state == MapState::VIEWABLE)
            })
            .unwrap_or(false)
    }
    pub fn show_from_tray(self) {
        if let Ok((c, _)) = connect() {
            let _ = c.map_window(self.0);
            let _ = c.flush();
        }
    }
    pub fn appearance(self, pin: bool, opacity: u8) -> Result<(), String> {
        self.apply(pin, opacity).map_err(|e| e.to_string())
    }
    fn apply(self, pin: bool, opacity: u8) -> ResultX<()> {
        let (c, root) = connect()?;
        let state = atom(&c, "_NET_WM_STATE")?;
        let above = atom(&c, "_NET_WM_STATE_ABOVE")?;
        if c.get_window_attributes(self.0)?.reply()?.map_state == MapState::UNMAPPED {
            let props = c
                .get_property(false, self.0, state, AtomEnum::ATOM, 0, 256)?
                .reply()?;
            let mut values: Vec<_> = props
                .value32()
                .into_iter()
                .flatten()
                .filter(|v| *v != above)
                .collect();
            if pin {
                values.push(above)
            }
            c.change_property32(PropMode::REPLACE, self.0, state, AtomEnum::ATOM, &values)?;
        } else {
            let event = ClientMessageEvent::new(32, self.0, state, [pin as u32, above, 0, 1, 0]);
            c.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
                event,
            )?;
        }
        c.change_property32(
            PropMode::REPLACE,
            self.0,
            atom(&c, "_NET_WM_WINDOW_OPACITY")?,
            AtomEnum::CARDINAL,
            &[(u64::from(opacity) * u64::from(u32::MAX) / 100) as u32],
        )?
        .check()?;
        Ok(())
    }
}
