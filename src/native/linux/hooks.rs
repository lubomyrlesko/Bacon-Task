use super::{
    ResultX, Window, connect,
    input::{Input, Keys, pointer},
    screens,
    tray::Tray,
};
#[cfg(test)]
use crate::sequence::Action;
use crate::{
    config::Options,
    hotkeys::{self, Command},
    playback::{self, Control},
    recorder::Recorder,
    sequence::{Block, Track},
};
use std::{
    io::{Read, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::Instant,
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xinput::{self, ConnectionExt as _},
        xkb::{self, ConnectionExt as _},
        xproto::*,
    },
    rust_connection::RustConnection,
};
pub enum Request {
    Bind([u8; 4]),
    Tray(bool),
    Record(Arc<AtomicUsize>),
    Play(Vec<Block>, Options, Arc<Control>, bool),
    Stop,
    Quit,
}
pub enum Notice {
    Shortcut(Command),
    Recorded(Option<Track>),
    Finished(Result<(), String>),
    Error(String),
    Bound(Result<(), String>),
    SharedShortcuts(bool),
}

pub struct Service {
    tx: Sender<Request>,
    pub rx: Receiver<Notice>,
    wake: UnixStream,
    failure: Sender<Notice>,
    thread: Option<JoinHandle<()>>,
}
impl Service {
    pub fn start(
        window: Window,
        keys: [u8; 4],
        tray: bool,
        ctx: eframe::egui::Context,
    ) -> Result<Self, String> {
        let guard = crate::storage::linux_instance_guard()?;
        let (tx, requests) = mpsc::channel();
        let (notify, rx) = mpsc::channel();
        let failure = notify.clone();
        let (wake, reader) = UnixStream::pair().map_err(|e| e.to_string())?;
        let writer = wake.try_clone().map_err(|e| e.to_string())?;
        let thread = thread::Builder::new()
            .name("X11 controls".into())
            .spawn(move || {
                let _guard = guard;
                let post = |event| {
                    let _ = notify.send(event);
                    ctx.request_repaint();
                };
                let result = pump(window, keys, tray, requests, reader, writer, &post);
                if let Err(e) = result {
                    window.show_from_tray();
                    post(Notice::Finished(Err(format!(
                        "X11 controls unavailable: {e}"
                    ))));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            tx,
            rx,
            wake,
            failure,
            thread: Some(thread),
        })
    }
    pub fn send(&self, r: Request) {
        if let Err(mpsc::SendError(r)) = self.tx.send(r) {
            let error = "X11 control thread stopped. Restart Bacon Task.".to_owned();
            let notice = match r {
                Request::Bind(_) => Notice::Bound(Err(error)),
                Request::Quit | Request::Tray(_) => return,
                _ => Notice::Finished(Err(error)),
            };
            let _ = self.failure.send(notice);
        } else {
            let _ = (&self.wake).write_all(&[1]);
        }
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.send(Request::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

// Only grab bare function keys and lock-key variants. Grabbing AnyModifier
// also claims desktop shortcuts such as Alt+F8 and Alt+F10 on GNOME.
fn shortcut_modifiers(c: &RustConnection, map: &Keys) -> ResultX<Vec<ModMask>> {
    let locks = [
        map.code(0x14, 0, false).ok(), // Caps Lock
        map.code(0x90, 0, true).ok(),  // Num Lock
        map.code(0x91, 0, false).ok(), // Scroll Lock
    ];
    let mapping = c.get_modifier_mapping()?.reply()?.keycodes;
    let per_modifier = mapping.len() / 8;
    let mut masks = vec![0_u16];
    if per_modifier > 0 {
        for (i, group) in mapping.chunks_exact(per_modifier).enumerate() {
            let mut keys = group.iter().copied().filter(|&key| key != 0).peekable();
            // Ignore a modifier only if every key in the group is a lock key.
            if keys.peek().is_some() && keys.all(|key| locks.contains(&Some(key))) {
                let bit = 1_u16 << i;
                let variants: Vec<_> = masks.iter().map(|mask| mask | bit).collect();
                masks.extend(variants);
            }
        }
    }
    Ok(masks.into_iter().map(ModMask::from).collect())
}

#[derive(Default)]
struct Bindings {
    codes: Vec<u8>,
    held: Vec<u8>,
    grabs: Vec<(u8, ModMask)>,
    modifiers: Vec<ModMask>,
    shared: bool,
}
impl Bindings {
    fn bind(&mut self, c: &RustConnection, r: u32, map: &Keys, keys: [u8; 4]) -> ResultX<()> {
        hotkeys::validate(keys)?;
        let mut codes = vec![];
        for n in keys.into_iter().chain([12]) {
            let code = map
                .code(hotkeys::virtual_key(n) as u16, 0, false)
                .map_err(|_| format!("F{n} is unavailable on this keyboard."))?;
            if !codes.contains(&code) {
                codes.push(code);
            }
        }
        let modifiers = shortcut_modifiers(c, map)?;
        let desired: Vec<_> = codes
            .iter()
            .flat_map(|&code| modifiers.iter().map(move |&mask| (code, mask)))
            .collect();
        // Try exclusive plain-key grabs first. If another X11 client owns
        // any shortcut, use XI2 raw events for all controls instead.
        let mut acquired = vec![];
        let mut shared = false;
        for &(code, mask) in &desired {
            if self.grabs.contains(&(code, mask)) {
                continue;
            }
            if c.grab_key(false, r, mask, code, GrabMode::ASYNC, GrabMode::ASYNC)?
                .check()
                .is_err()
            {
                shared = true;
                break;
            }
            acquired.push((code, mask));
        }
        if shared {
            for (code, mask) in acquired.into_iter().chain(self.grabs.drain(..)) {
                c.ungrab_key(code, r, mask)?.check()?;
            }
        } else {
            for &(old, mask) in &self.grabs {
                if !desired.contains(&(old, mask)) {
                    c.ungrab_key(old, r, mask)?.check()?;
                }
            }
            self.grabs = desired;
        }
        c.flush()?;
        self.codes = codes;
        self.modifiers = modifiers;
        self.shared = shared;
        self.held.clear();
        Ok(())
    }
    fn plain(&self, c: &RustConnection, root: u32) -> ResultX<bool> {
        let mask = u16::from(c.query_pointer(root)?.reply()?.mask) & 0xff;
        Ok(self.modifiers.contains(&ModMask::from(mask)))
    }
    fn is_stop_key(&self, code: u8) -> bool {
        self.codes
            .get(3..)
            .is_some_and(|codes| codes.contains(&code))
    }
    fn press(&mut self, code: u8) -> Option<Command> {
        let i = self.codes.iter().position(|k| *k == code)?;
        if self.held.contains(&code) {
            return None;
        }
        self.held.push(code);
        Some(*hotkeys::ACTIONS.get(i).unwrap_or(&Command::Stop))
    }
}

struct Capture {
    c: RustConnection,
    root: u32,
    frame: u32,
    rec: Recorder,
    count: Arc<AtomicUsize>,
}
impl Capture {
    fn start(count: Arc<AtomicUsize>, win: Window) -> ResultX<Self> {
        let (c, root) = connect()?;
        let (desktop, monitors) = screens(&c, root)?;
        let mut frame = win.0;
        while frame != root {
            let parent = c.query_tree(frame)?.reply()?.parent;
            if parent == root {
                break;
            }
            frame = parent;
        }
        c.xinput_xi_query_version(2, 1)?.reply()?;
        let mask = xinput::XIEventMask::RAW_KEY_PRESS
            | xinput::XIEventMask::RAW_KEY_RELEASE
            | xinput::XIEventMask::RAW_BUTTON_PRESS
            | xinput::XIEventMask::RAW_BUTTON_RELEASE
            | xinput::XIEventMask::RAW_MOTION;
        c.xinput_xi_select_events(
            root,
            &[xinput::EventMask {
                deviceid: 1,
                mask: vec![mask],
            }],
        )?
        .check()?;
        Ok(Self {
            c,
            root,
            frame,
            rec: Recorder::new(desktop, monitors),
            count,
        })
    }
    fn event(
        &mut self,
        e: Event,
        win: Window,
        tray: Option<&Tray>,
        keys: &Keys,
        b: &Bindings,
    ) -> ResultX<()> {
        let now = Instant::now();
        let a = match e {
            Event::XinputRawKeyPress(k) | Event::XinputRawKeyRelease(k) => {
                let down = k.event_type == xinput::RAW_KEY_PRESS_EVENT;
                let code = u8::try_from(k.detail)?;
                if b.codes.contains(&code)
                    || (down && self.c.get_input_focus()?.reply()?.focus == win.0)
                {
                    return Ok(());
                }
                keys.action(code, down)?
            }
            Event::XinputRawButtonPress(_)
            | Event::XinputRawButtonRelease(_)
            | Event::XinputRawMotion(_) => {
                let (n, down) = match e {
                    Event::XinputRawButtonPress(k) => (k.detail, true),
                    Event::XinputRawButtonRelease(k) => (k.detail, false),
                    _ => (0, false),
                };
                let p = self.c.query_pointer(self.root)?.reply()?;
                let (x, y) = (i32::from(p.root_x), i32::from(p.root_y));
                if !self.rec.track.desktop.contains(x, y) {
                    return Err("Desktop changed while recording".into());
                }
                if (p.child == self.frame || p.child == win.0)
                    && (n == 0 || down || !self.rec.dragging())
                {
                    return Ok(());
                }
                if n != 0
                    && down
                    && let Some(t) = tray
                {
                    let pos = self
                        .c
                        .translate_coordinates(self.root, t.0, p.root_x, p.root_y)?
                        .reply()?;
                    let g = self.c.get_geometry(t.0)?.reply()?;
                    if (pos.dst_x as u16) < g.width && (pos.dst_y as u16) < g.height {
                        return Ok(());
                    }
                }
                let Some(action) = pointer(n, down, x, y) else {
                    return Ok(());
                };
                action
            }
            _ => return Ok(()),
        };
        let ok = self.rec.push(a, now);
        self.count
            .store(self.rec.track.events.len(), Ordering::Relaxed);
        if !ok {
            return Err("Recording event limit reached".into());
        }
        Ok(())
    }
}
fn finish(cap: &mut Option<Capture>, post: &impl Fn(Notice)) {
    if let Some(session) = cap.take() {
        let track = session.rec.track;
        drop(session.c);
        post(Notice::Recorded(
            (!track.events.is_empty()).then_some(track),
        ));
    }
}

struct Worker {
    ctrl: Arc<Control>,
    handle: Option<JoinHandle<Result<(), String>>>,
    restore: Option<Window>,
}
impl Worker {
    fn join(&mut self) -> Result<(), String> {
        self.ctrl.stop();
        let result = self.handle.take().map_or(Ok(()), |h| {
            h.join()
                .unwrap_or_else(|_| Err("Playback worker failed".into()))
        });
        if let Some(w) = self.restore.take() {
            w.show_from_tray()
        }
        result
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.join();
    }
}

fn dispatch(
    cmd: Command,
    cap: &mut Option<Capture>,
    worker: &Option<Worker>,
    post: &impl Fn(Notice),
) {
    if let Some(w) = worker {
        match cmd {
            Command::Stop => w.ctrl.stop(),
            Command::Pause => w.ctrl.toggle(),
            _ => {}
        }
    } else if cap.is_some() {
        if matches!(cmd, Command::Stop | Command::Record) {
            finish(cap, post);
        }
    } else {
        post(Notice::Shortcut(cmd));
    }
}

fn fd(n: i32) -> libc::pollfd {
    libc::pollfd {
        fd: n,
        events: libc::POLLIN,
        revents: 0,
    }
}

fn pump(
    win: Window,
    mut keys: [u8; 4],
    tray_enabled: bool,
    rx: Receiver<Request>,
    mut reader: UnixStream,
    writer: UnixStream,
    post: &impl Fn(Notice),
) -> ResultX<()> {
    let (c, r) = connect()?;
    c.xkb_use_extension(1, 0)?.reply()?;
    let flag = xkb::PerClientFlag::DETECTABLE_AUTO_REPEAT;
    let flags = c
        .xkb_per_client_flags(256u16, flag, flag, 0u32.into(), 0u32.into(), 0u32.into())?
        .reply()?;
    if !flags.value.contains(flag) {
        return Err("XKB detectable repeat required".into());
    }
    let mut map = Keys::read(&c)?;
    let mut bindings = Bindings::default();
    // XI2 2.1 raw events are delivered even when another client grabs input.
    let xi = c.xinput_xi_query_version(2, 1)?.reply()?;
    if (xi.major_version, xi.minor_version) < (2, 1) {
        return Err("XInput 2.1 is required for global shortcuts".into());
    }
    c.xinput_xi_select_events(
        r,
        &[xinput::EventMask {
            deviceid: 1,
            mask: vec![xinput::XIEventMask::RAW_KEY_PRESS | xinput::XIEventMask::RAW_KEY_RELEASE],
        }],
    )?
    .check()?;
    match bindings.bind(&c, r, &map, keys) {
        Ok(()) => post(Notice::SharedShortcuts(bindings.shared)),
        Err(e) => post(Notice::Error(e.to_string())),
    }
    let mut tray = tray_enabled.then(|| Tray::dock(&c, r).ok()).flatten();
    let mut cap: Option<Capture> = None;
    let mut worker: Option<Worker> = None;
    loop {
        while let Some(e) = c.poll_for_event()? {
            match e {
                Event::XinputRawKeyPress(k) => {
                    let code = u8::try_from(k.detail)?;
                    if bindings.is_stop_key(code) && (worker.is_some() || cap.is_some()) {
                        // Emergency stop also works with held modifiers.
                        if let Some(w) = &worker {
                            w.ctrl.stop();
                        }
                        finish(&mut cap, post);
                    } else if bindings.shared
                        && bindings.codes.contains(&code)
                        && bindings.plain(&c, r)?
                        && !k.flags.contains(xinput::KeyEventFlags::KEY_REPEAT)
                        && let Some(cmd) = bindings.press(code)
                    {
                        dispatch(cmd, &mut cap, &worker, post);
                    }
                }
                Event::XinputRawKeyRelease(k) if bindings.shared => {
                    bindings.held.retain(|v| u32::from(*v) != k.detail);
                }
                Event::KeyRelease(k) if !bindings.shared => {
                    bindings.held.retain(|v| *v != k.detail);
                }
                Event::KeyPress(k) if !bindings.shared && k.response_type & 128 == 0 => {
                    if let Some(cmd) = bindings.press(k.detail) {
                        dispatch(cmd, &mut cap, &worker, post);
                    }
                }
                Event::MappingNotify(m)
                    if matches!(m.request, Mapping::KEYBOARD | Mapping::MODIFIER) =>
                {
                    if let Some(w) = &worker {
                        w.ctrl.stop()
                    }
                    finish(&mut cap, post);
                    map = Keys::read(&c)?;
                    match bindings.bind(&c, r, &map, keys) {
                        Ok(()) => post(Notice::SharedShortcuts(bindings.shared)),
                        Err(e) => {
                            c.ungrab_key(0, r, ModMask::ANY)?.check()?;
                            bindings = Bindings::default();
                            post(Notice::Error(e.to_string()));
                        }
                    }
                }
                Event::Expose(e) => {
                    if let Some(t) = &tray
                        && t.0 == e.window
                    {
                        let _ = t.paint(&c);
                    }
                }
                Event::ButtonPress(e) if tray.as_ref().is_some_and(|t| t.0 == e.event) => {
                    win.show_from_tray()
                }
                Event::DestroyNotify(e) if tray.as_ref().is_some_and(|t| t.0 == e.window) => {
                    tray = None
                }
                _ => {}
            }
        }
        for req in rx.try_iter() {
            match req {
                Request::Quit => return Ok(()),
                Request::Stop => {
                    finish(&mut cap, post);
                    if let Some(w) = &worker {
                        w.ctrl.stop()
                    }
                }
                Request::Tray(enabled) => {
                    if !enabled {
                        if let Some(t) = tray.take() {
                            c.destroy_window(t.0)?;
                            c.flush()?;
                        }
                    } else if tray.is_none() {
                        tray = Tray::dock(&c, r).ok()
                    }
                }
                Request::Bind(new) => {
                    let result = bindings.bind(&c, r, &map, new).map_err(|e| e.to_string());
                    if result.is_ok() {
                        keys = new;
                        post(Notice::SharedShortcuts(bindings.shared));
                    }
                    post(Notice::Bound(result))
                }
                Request::Record(_) | Request::Play(..) if bindings.codes.is_empty() => {
                    post(Notice::Finished(Err(
                        "No global shortcuts configured. Reset and apply shortcuts in Settings."
                            .into(),
                    )))
                }
                Request::Record(_) | Request::Play(..) if worker.is_some() || cap.is_some() => {
                    post(Notice::Finished(Err(
                        "Another recording or playback is still active.".into(),
                    )))
                }
                Request::Record(n) => match Capture::start(n, win) {
                    Ok(session) => cap = Some(session),
                    Err(e) => post(Notice::Finished(Err(e.to_string()))),
                },
                Request::Play(blocks, opts, ctrl, hide) => {
                    // A game or dialog may already own the keyboard despite passive grabs.
                    if c.grab_keyboard(false, r, 0u32, GrabMode::ASYNC, GrabMode::ASYNC)?
                        .reply()?
                        .status
                        != GrabStatus::SUCCESS
                    {
                        post(Notice::Finished(Err(
                            "Keyboard is grabbed by another application. F12 unavailable.".into(),
                        )));
                        continue;
                    }
                    c.ungrab_keyboard(0u32)?.check()?;
                    bindings.held.clear();
                    let mut out = match Input::prepare(map.clone(), &bindings.codes, &blocks) {
                        Ok(out) => out,
                        Err(e) => {
                            post(Notice::Finished(Err(e.to_string())));
                            continue;
                        }
                    };
                    let control = ctrl.clone();
                    let mut wake = writer.try_clone()?;
                    if hide {
                        c.unmap_window(win.0)?.check()?;
                    }
                    let handle =
                        thread::Builder::new()
                            .name("XTEST playback".into())
                            .spawn(move || {
                                let result =
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        playback::run(&mut out, &control, &blocks, opts)
                                    }))
                                    .unwrap_or_else(|_| Err("Playback worker failed".into()));
                                let _ = wake.write_all(&[2]);
                                result
                            })?;
                    worker = Some(Worker {
                        ctrl,
                        handle: Some(handle),
                        restore: hide.then_some(win),
                    });
                }
            }
        }
        if let Some(session) = &mut cap
            && let Some(e) = session.c.poll_for_event()?
        {
            if let Err(e) = session.event(e, win, tray.as_ref(), &map, &bindings) {
                finish(&mut cap, post);
                post(Notice::Error(e.to_string()))
            }
            continue;
        }
        // Wake only for an X event, a UI request or completion of playback.
        let mut fds = [
            fd(reader.as_raw_fd()),
            fd(c.stream().as_raw_fd()),
            fd(cap.as_ref().map_or(-1, |s| s.c.stream().as_raw_fd())),
        ];
        // SAFETY: the three borrowed descriptors outlive this blocking call.
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, -1) } < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e.into());
        }
        if fds[0].revents != 0 {
            let mut buf = [0; 1];
            reader.read_exact(&mut buf)?;
            if buf[0] == 2
                && let Some(mut w) = worker.take()
            {
                post(Notice::Finished(w.join()))
            }
        }
    }
}

#[test]
fn repeat_and_fixed_stop() {
    let mut b = Bindings {
        codes: vec![74, 75, 76, 77, 78],
        held: vec![],
        ..Default::default()
    };
    assert_eq!(b.press(74), Some(Command::Record));
    assert_eq!(b.press(74), None);
    assert_eq!(b.press(78), Some(Command::Stop));
}
#[test]
#[ignore = "isolated Xvfb only"]
fn x11_integration() -> ResultX<()> {
    use crate::playback::Output;
    let (c, r) = connect()?;
    let map = Keys::read(&c)?;
    let (other, root) = connect()?;
    // GNOME uses Alt+F8/Alt+F10. A modified grab must not prevent Bacon Task
    // from claiming F8 alone, but a competing plain F8 grab uses shared mode.
    let f8 = map.code(hotkeys::virtual_key(8) as u16, 0, false)?;
    other
        .grab_key(
            false,
            root,
            ModMask::M1,
            f8,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
        )?
        .check()?;
    let mut b = Bindings::default();
    b.bind(&c, r, &map, [8, 9, 10, 12])?;
    assert!(!b.shared);
    let mut fallback = Bindings::default();
    fallback.bind(&other, root, &map, [8, 9, 10, 12])?;
    assert!(fallback.shared);
    assert!(fallback.grabs.is_empty());
    let mut cap = Capture::start(Arc::new(AtomicUsize::new(0)), Window(r))?;
    let mut out = Input::prepare(map.clone(), &b.codes, &[])?;
    let desktop = screens(&c, r)?.0;
    out.send(Action::Move { x: 51, y: 72 }, desktop, false)?;
    let p = c.query_pointer(r)?.reply()?;
    assert_eq!((p.root_x, p.root_y), (51, 72));
    for down in [true, false] {
        out.send(
            Action::Key {
                vk: 65,
                scan: 30,
                extended: false,
                down,
            },
            desktop,
            false,
        )?;
    }
    cap.c.get_input_focus()?.reply()?;
    while let Some(e) = cap.c.poll_for_event()? {
        cap.event(e, Window(r), None, &map, &b)?;
    }
    assert!(cap.rec.track.events.iter().any(|e| matches!(
        e.action,
        Action::Key {
            vk: 65,
            down: true,
            ..
        }
    )));
    Ok(())
}

#[test]
#[ignore = "isolated Xvfb only"]
fn x11_integration_service() -> ResultX<()> {
    service_test(false)
}

#[test]
#[ignore = "isolated Xvfb only"]
fn x11_integration_service_shared() -> ResultX<()> {
    service_test(true)
}

#[cfg(test)]
fn service_test(shared: bool) -> ResultX<()> {
    use crate::{
        playback::Output,
        sequence::{Button, Event as MacroEvent, Track},
    };
    use std::time::Duration;
    let (c, r) = connect()?;
    let id = c.generate_id()?;
    c.create_window(
        0,
        id,
        r,
        300,
        300,
        100,
        100,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new(),
    )?
    .check()?;
    c.map_window(id)?.check()?;
    let keys = [8, 9, 10, 12];
    if shared {
        let map = Keys::read(&c)?;
        for n in keys {
            let code = map.code(hotkeys::virtual_key(n) as u16, 0, false)?;
            c.grab_key(
                false,
                r,
                ModMask::ANY,
                code,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            )?
            .check()?;
        }
    }
    let service = Service::start(Window(id), keys, false, Default::default())?;
    assert!(crate::storage::linux_instance_guard().is_err());
    let receive = || service.rx.recv_timeout(Duration::from_secs(3));
    assert!(matches!(receive()?, Notice::SharedShortcuts(mode) if mode == shared));
    service.send(Request::Bind(keys));
    assert!(matches!(receive()?, Notice::SharedShortcuts(mode) if mode == shared));
    match receive()? {
        Notice::Bound(Ok(())) => {}
        Notice::Bound(Err(e)) | Notice::Finished(Err(e)) | Notice::Error(e) => return Err(e.into()),
        _ => panic!("unexpected startup notice"),
    }
    let (d, monitors) = screens(&c, r)?;
    let mut out = Input::prepare(Keys::read(&c)?, &[], &[])?;
    let mut key = |vk, scan| -> ResultX<()> {
        for down in [true, false] {
            out.send(
                Action::Key {
                    vk,
                    scan,
                    extended: false,
                    down,
                },
                d,
                false,
            )?;
        }
        Ok(())
    };
    key(0x77, 66)?;
    assert!(matches!(receive()?, Notice::Shortcut(Command::Record)));
    let count = Arc::new(AtomicUsize::new(0));
    service.send(Request::Record(count.clone()));
    for _ in 0..50 {
        thread::sleep(Duration::from_millis(10));
        key(65, 30)?;
        if count.load(Ordering::Relaxed) >= 2 {
            break;
        }
    }
    key(0x77, 66)?;
    let Notice::Recorded(Some(track)) = receive()? else {
        panic!("missing recording")
    };
    assert!(
        track
            .events
            .iter()
            .all(|e| matches!(e.action, Action::Key { vk: 65, .. }))
    );
    let opts = Options {
        start_s: 0,
        ..Default::default()
    };
    let control = Arc::new(Control::new(opts, "X11".into()));
    let track = Track {
        desktop: d,
        monitors,
        events: vec![
            MacroEvent {
                delay_us: 0,
                action: Action::Button {
                    x: 50,
                    y: 50,
                    button: Button::Left,
                    down: true,
                },
            },
            MacroEvent {
                delay_us: 7_200_000_000,
                action: Action::Move { x: 10, y: 10 },
            },
        ],
    };
    service.send(Request::Play(
        vec![Block::Play {
            name: "test".into(),
            track: Arc::new(track),
        }],
        opts,
        control.clone(),
        true,
    ));
    let held = || -> ResultX<bool> {
        Ok(c.query_pointer(r)?
            .reply()?
            .mask
            .contains(KeyButMask::BUTTON1))
    };
    for _ in 0..100 {
        if held()? {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(held()?);
    assert!(!Window(id).is_visible());
    key(0x79, 68)?;
    for _ in 0..100 {
        if control.snapshot().state == playback::State::Paused {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(control.snapshot().state, playback::State::Paused);
    // F12 must still stop while a modifier is physically held, without
    // taking ownership of the desktop's Ctrl+F12 shortcut.
    let mut modifier = Input::prepare(Keys::read(&c)?, &[], &[])?;
    modifier.send(
        Action::Key {
            vk: 162,
            scan: 29,
            extended: false,
            down: true,
        },
        d,
        false,
    )?;
    let stop_result = key(0x7b, 88);
    modifier.send(
        Action::Key {
            vk: 162,
            scan: 29,
            extended: false,
            down: false,
        },
        d,
        false,
    )?;
    stop_result?;
    assert!(matches!(receive()?, Notice::Finished(Ok(()))));
    assert!(!held()?);
    assert!(Window(id).is_visible());
    Ok(())
}
