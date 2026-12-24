use super::{
    Window,
    diagnostics::{Diagnostics, bump},
    input::{TAG, WindowsInput},
    last_error, layout,
    raw_mouse::{Packet, RawMouse},
    tray::*,
};
use crate::{
    config::Options,
    hotkeys::{self, Command},
    playback::{self, Control},
    recorder::Recorder,
    sequence::{Action, Block, Button, Track},
};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::PtInRect,
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const REQUEST: u32 = WM_APP + 1;
const FINISHED: u32 = WM_APP + 2;
const END_RECORD: u32 = WM_APP + 3;
const LIMIT: u32 = WM_APP + 4;

#[cfg(test)]
mod tests;

pub enum Request {
    Bind([u8; 4]),
    Tray(bool),
    Record(Arc<AtomicUsize>, bool, bool),
    Play(Vec<Block>, Options, Arc<Control>, bool),
    Stop,
    Quit,
}
pub enum Notice {
    Shortcut(Command),
    Recorded(Option<Track>),
    RecordingProgress,
    DiagnosticReport(String),
    Finished(Result<(), String>),
    Error(String),
    Bound(Result<(), String>),
}
pub struct Service {
    id: u32,
    tx: Sender<Request>,
    pub rx: Receiver<Notice>,
    thread: Option<JoinHandle<()>>,
}
impl Service {
    pub fn start(
        window: Window,
        keys: [u8; 4],
        tray: bool,
        ctx: eframe::egui::Context,
    ) -> Result<Self, String> {
        let (tx, requests) = mpsc::channel();
        let (notify, rx) = mpsc::channel();
        let (ready, id) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("control".into())
            .spawn(move || {
                // SAFETY: Initialize this thread's message queue before publishing its ID.
                let tid = unsafe {
                    PeekMessageW(&mut MSG::default(), null_mut(), 0, 0, PM_NOREMOVE);
                    GetCurrentThreadId()
                };
                let _ = ready.send(tid);
                pump(window, keys, tray, requests, |notice| {
                    let _ = notify.send(notice);
                    ctx.request_repaint();
                });
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            id: id.recv().map_err(|e| e.to_string())?,
            tx,
            rx,
            thread: Some(thread),
        })
    }
    pub fn send(&self, r: Request) {
        if self.tx.send(r).is_ok() {
            post(self.id, REQUEST)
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
fn post(id: u32, msg: u32) {
    // SAFETY: Thread messages only signal readiness. Payloads travel through Rust channels.
    unsafe {
        PostThreadMessageW(id, msg, 0, 0);
    }
}
fn signal(msg: u32) {
    // SAFETY: Low level callbacks run on the installing thread.
    post(unsafe { GetCurrentThreadId() }, msg);
}

struct Active {
    keys: [u8; 4],
    pressed: [bool; 4],
    window: Window,
    tray: RECT,
    recording: Option<(Recorder, Arc<AtomicUsize>)>,
    diagnostics: Option<Diagnostics>,
    playing: Option<Arc<Control>>,
    closing: bool,
}
impl Active {
    fn capture(&mut self, a: Action) {
        if self.closing {
            return;
        }
        if let Some((r, n)) = &mut self.recording {
            if !r.push(a, Instant::now()) {
                self.closing = true;
                signal(LIMIT)
            }
            n.store(r.track.events.len(), Ordering::Relaxed);
        }
    }
    fn mouse_event(&mut self, action: Action, over_controls: impl FnOnce() -> bool) {
        let Some((rec, _)) = &self.recording else {
            return;
        };
        let before = rec.track.events.len();
        let button = matches!(action, Action::Button { .. });
        if let Some(d) = &self.diagnostics {
            bump(&d.counters.mouse_candidates);
            if button {
                bump(&d.counters.button_candidates);
            }
        }
        // Preserve the entire path and release of a drag that began outside
        // Bacon Task, even if it briefly crosses the controls.
        let continuing_drag = rec.dragging()
            && matches!(
                action,
                Action::Move { .. } | Action::Button { down: false, .. }
            );
        if continuing_drag || !over_controls() {
            self.capture(action);
            if let Some(d) = &self.diagnostics
                && self
                    .recording
                    .as_ref()
                    .is_some_and(|(r, _)| r.track.events.len() > before)
            {
                bump(&d.counters.stored_mouse);
                if button {
                    bump(&d.counters.stored_buttons);
                }
            }
        } else if let Some(d) = &self.diagnostics {
            bump(&d.counters.filtered_mouse);
            if button {
                bump(&d.counters.filtered_buttons);
            }
        }
    }

    fn capture_mouse(&mut self, action: Action, point: POINT) {
        let window = self.window;
        let tray = self.tray;
        self.mouse_event(action, || {
            // SAFETY: The point and cached tray rectangle are local values.
            (unsafe { PtInRect(&tray, point) } != 0) || window.owns_point(point)
        });
    }

    fn shortcut(&mut self, vk: u32, down: bool) -> bool {
        let Some(command) = hotkeys::action(self.keys, vk) else {
            return false;
        };
        let slot = command as usize;
        if std::mem::replace(&mut self.pressed[slot], down) || !down {
            return true;
        }
        if let Some(c) = &self.playing {
            match command {
                Command::Stop => c.stop(),
                Command::Pause => c.toggle(),
                _ => {}
            }
        } else if matches!(command, Command::Stop | Command::Record) {
            self.closing = true;
            signal(END_RECORD);
        }
        true
    }

    fn key_event(&mut self, k: &KBDLLHOOKSTRUCT) -> bool {
        if let Some(d) = &self.diagnostics {
            bump(&d.counters.hook_keyboard);
        }
        // The Windows injection flag also covers on-screen keyboards and other
        // accessibility tools. Only our private SendInput tag identifies a replay.
        if k.dwExtraInfo == TAG {
            return false;
        }
        let down = k.flags & LLKHF_UP == 0;
        if self.shortcut(k.vkCode, down) {
            return true;
        }
        // Playback only handles the session controls. Do not retain other keys.
        if self.recording.is_some()
            // SAFETY: The foreground handle is used for an immediate ownership check.
            && (!down || !self.window.owns(unsafe { GetForegroundWindow() }))
        {
            self.capture(Action::Key {
                vk: k.vkCode as u16,
                scan: k.scanCode as u16,
                extended: k.flags & LLKHF_EXTENDED != 0,
                down,
            });
        }
        false
    }
}

thread_local! {static SESSION:RefCell<Option<Active>>=const{RefCell::new(None)};}

unsafe extern "system" fn keyboard(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: Windows passes a KBDLLHOOKSTRUCT until this callback returns.
        let k = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        let consumed = SESSION.with(|cell| {
            let Ok(mut session) = cell.try_borrow_mut() else {
                return false;
            };
            session.as_mut().is_some_and(|s| s.key_event(k))
        });
        if consumed {
            return 1;
        }
    }
    // SAFETY: Forward original untouched arguments to the next registered hook.
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}
fn mouse_action(msg: u32, k: &MSLLHOOKSTRUCT) -> Option<Action> {
    if k.dwExtraInfo == TAG {
        return None;
    }
    let (x, y) = (k.pt.x, k.pt.y);
    let hi = (k.mouseData >> 16) as i16;
    let (button, down) = match msg {
        WM_MOUSEMOVE => return Some(Action::Move { x, y }),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            return (hi != 0).then_some(Action::Wheel {
                x,
                y,
                horizontal: msg == WM_MOUSEHWHEEL,
                delta: hi,
            });
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => (Button::Left, msg == WM_LBUTTONDOWN),
        WM_RBUTTONDOWN | WM_RBUTTONUP => (Button::Right, msg == WM_RBUTTONDOWN),
        WM_MBUTTONDOWN | WM_MBUTTONUP => (Button::Middle, msg == WM_MBUTTONDOWN),
        WM_XBUTTONDOWN | WM_XBUTTONUP => (
            if hi == 1 { Button::X1 } else { Button::X2 },
            msg == WM_XBUTTONDOWN,
        ),
        _ => return None,
    };
    Some(Action::Button { x, y, button, down })
}
unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: Windows guarantees this structure for HC_ACTION only.
        let k = unsafe { &*(l as *const MSLLHOOKSTRUCT) };
        SESSION.with(|cell| {
            let Ok(mut session) = cell.try_borrow_mut() else {
                return;
            };
            let Some(s) = session.as_mut() else { return };
            if let Some(d) = &s.diagnostics {
                bump(&d.counters.hook_mouse);
            }
            if let Some(a) = mouse_action(w as u32, k) {
                s.capture_mouse(a, k.pt);
            }
        });
    }
    // SAFETY: Pass all mouse messages through.
    unsafe { CallNextHookEx(null_mut(), code, w, l) }
}

struct Hooks {
    handles: Vec<HHOOK>,
    raw_mouse: Option<RawMouse>,
}
impl Hooks {
    fn install(mut session: Active, raw_target: Option<HWND>) -> Result<Self, String> {
        let mut hooks = Self {
            handles: vec![],
            raw_mouse: raw_target.map(RawMouse::start).transpose()?,
        };
        // SAFETY: Callbacks have static code lifetimes. Install and remove on
        // the same message thread. If the second hook fails, Drop removes the first.
        unsafe {
            for (i, key) in session.keys.iter().enumerate() {
                session.pressed[i] = GetAsyncKeyState(hotkeys::virtual_key(*key) as i32) < 0;
            }
            let module = GetModuleHandleW(null());
            let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0);
            if kb.is_null() {
                return Err(last_error());
            }
            hooks.handles.push(kb);
            if session.recording.is_some() && hooks.raw_mouse.is_none() {
                let m = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0);
                if m.is_null() {
                    return Err(last_error());
                }
                hooks.handles.push(m);
            }
        }
        SESSION.with(|c| c.replace(Some(session)));
        Ok(hooks)
    }
}
impl Drop for Hooks {
    fn drop(&mut self) {
        // SAFETY: Each handle was installed successfully and is consumed once.
        for h in self.handles.drain(..) {
            unsafe {
                UnhookWindowsHookEx(h);
            }
        }
        SESSION.with(|c| c.replace(None));
        self.raw_mouse.take();
    }
}
fn unbind() {
    // SAFETY: Thread-local registration IDs; unregistered IDs are harmless.
    for i in 0..4 {
        unsafe {
            UnregisterHotKey(null_mut(), i);
        }
    }
}
fn bind(keys: [u8; 4]) -> Result<(), String> {
    hotkeys::validate(keys)?;
    let mut conflicts = vec![];
    for (i, k) in keys.into_iter().enumerate() {
        // F12 is reserved for debugging. Use only the temporary session hook for it.
        if k == 12 {
            continue;
        }
        // SAFETY: Null HWND routes WM_HOTKEY to our dedicated message thread.
        if unsafe { RegisterHotKey(null_mut(), i as i32, MOD_NOREPEAT, hotkeys::virtual_key(k)) }
            == 0
        {
            conflicts.push(format!("F{k}"));
        }
    }
    if conflicts.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Shortcut unavailable: {}. Change it in Settings.",
            conflicts.join(", ")
        ))
    }
}

struct Worker {
    control: Arc<Control>,
    thread: JoinHandle<Result<(), String>>,
    restore: bool,
}
impl Worker {
    fn join(self, window: Window) -> Result<(), String> {
        self.control.stop();
        let result = self
            .thread
            .join()
            .unwrap_or_else(|_| Err("Playback worker failed.".into()));
        if self.restore {
            window.show(SW_SHOWNA)
        }
        result
    }
}

fn pump(
    window: Window,
    mut keys: [u8; 4],
    mut to_tray: bool,
    rx: Receiver<Request>,
    notify: impl Fn(Notice),
) {
    let mut tray = Tray::new();
    if !tray.installed {
        notify(Notice::Error(
            "Notification area unavailable. Minimize will use the taskbar.".into(),
        ))
    }
    if let Err(e) = bind(keys) {
        notify(Notice::Error(e))
    }
    let mut hooks: Option<Hooks> = None;
    let mut worker: Option<Worker> = None;
    let mut last_recorded_count = 0;
    let mut raw_read_error_shown = false;
    // SAFETY: Timer and queue are private to this control thread.
    let timer = unsafe { SetTimer(null_mut(), 0, 300, None) };
    let mut msg = MSG::default();
    // SAFETY: The message loop also dispatches LL hooks before GetMessage returns.
    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {
        let request = match msg.message {
            WM_HOTKEY if hooks.is_none() => {
                if let Some(&cmd) = hotkeys::ACTIONS.get(msg.wParam) {
                    if cmd == Command::Record && !window.is_visible() {
                        window.show_from_tray();
                    }
                    notify(Notice::Shortcut(cmd))
                }
                continue;
            }
            WM_INPUT
                if hooks
                    .as_ref()
                    .and_then(|h| h.raw_mouse.as_ref())
                    .is_some_and(|r| r.accepts(msg.hwnd)) =>
            {
                let packet = Packet::read(msg.lParam);
                SESSION.with(|cell| {
                    if let Some(d) = cell.borrow().as_ref().and_then(|s| s.diagnostics.as_ref()) {
                        bump(&d.counters.raw_messages);
                        match &packet {
                            Ok(Some(_)) => bump(&d.counters.raw_packets),
                            Err(_) => bump(&d.counters.raw_read_errors),
                            Ok(None) => {}
                        }
                    }
                });
                // SAFETY: Dispatch to the target message window so DefWindowProc
                // can clean up the WM_INPUT message, including foreground packets.
                unsafe {
                    DispatchMessageW(&msg);
                }
                match packet {
                    Ok(Some(packet)) => SESSION.with(|cell| {
                        if let Ok(mut session) = cell.try_borrow_mut()
                            && let Some(s) = session.as_mut()
                        {
                            packet.actions(|action| s.capture_mouse(action, packet.point));
                        }
                    }),
                    Ok(None) => {}
                    Err(error) if !raw_read_error_shown => {
                        raw_read_error_shown = true;
                        notify(Notice::Error(format!(
                            "Cannot read raw mouse input: {error}"
                        )));
                    }
                    Err(_) => {}
                }
                continue;
            }
            WM_TIMER => {
                SESSION.with(|cell| {
                    if let Some(d) = cell.borrow().as_ref().and_then(|s| s.diagnostics.as_ref()) {
                        bump(&d.counters.timer_ticks);
                    }
                });
                // Wake the UI independently of keyboard focus or pointer events
                // delivered to Bacon Task's own viewport.
                if let Some(count) = SESSION.with(|cell| {
                    cell.borrow()
                        .as_ref()
                        .and_then(|s| s.recording.as_ref())
                        .map(|(_, n)| n.load(Ordering::Relaxed))
                }) && count != last_recorded_count
                {
                    last_recorded_count = count;
                    notify(Notice::RecordingProgress);
                }
                if to_tray {
                    tray.minimize(window)
                }
                let registration = hooks
                    .as_mut()
                    .and_then(|h| h.raw_mouse.as_mut())
                    .map(RawMouse::ensure_registered);
                if let Some(result) = &registration {
                    SESSION.with(|cell| {
                        if let Some(d) = cell.borrow().as_ref().and_then(|s| s.diagnostics.as_ref())
                        {
                            bump(&d.counters.raw_registration_checks);
                            match result {
                                Ok(true) => bump(&d.counters.raw_rebinds),
                                Err(_) => bump(&d.counters.raw_registration_errors),
                                Ok(false) => {}
                            }
                        }
                    });
                }
                if let Some(Err(error)) = registration {
                    notify(Notice::Error(format!(
                        "Raw mouse registration lost: {error}"
                    )));
                    Request::Stop
                } else if worker.as_ref().is_some_and(|w| w.thread.is_finished()) {
                    Request::Stop
                } else {
                    continue;
                }
            }
            RESTORE => {
                window.show(SW_RESTORE);
                continue;
            }
            RECREATE => {
                tray.installed = false;
                tray.update(if hooks.is_none() {
                    "Idle"
                } else if worker.is_some() {
                    "Playing"
                } else {
                    "Recording"
                });
                if !tray.installed {
                    window.show(SW_SHOWNA)
                }
                continue;
            }
            LIMIT | END_RECORD if worker.is_none() => {
                if msg.message == LIMIT {
                    notify(Notice::Error("Recording reached its event limit.".into()))
                }
                Request::Stop
            }
            FINISHED if worker.is_some() => Request::Stop,
            REQUEST => match rx.try_recv() {
                Ok(r) => r,
                Err(_) => continue,
            },
            _ => {
                // SAFETY: Unhandled messages belong to the system or tray window.
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                continue;
            }
        };
        match request {
            Request::Quit => break,
            Request::Tray(enabled) => {
                to_tray = enabled;
                continue;
            }
            Request::Bind(next) if hooks.is_none() => {
                unbind();
                let result = bind(next);
                if result.is_err() {
                    unbind();
                    let _ = bind(keys);
                } else {
                    keys = next;
                }
                notify(Notice::Bound(result));
                continue;
            }
            Request::Stop if hooks.is_some() => {
                if let Some(w) = &worker {
                    if msg.message == REQUEST {
                        w.control.stop();
                        continue;
                    }
                    hooks.take();
                    if let Some(w) = worker.take() {
                        notify(Notice::Finished(w.join(window)));
                    }
                } else {
                    let active = SESSION.with(|c| c.borrow_mut().take());
                    hooks.take();
                    let track = active.and_then(|mut s| {
                        if let Some(diagnostics) = s.diagnostics.take() {
                            notify(Notice::DiagnosticReport(diagnostics.finish()));
                        }
                        s.recording.map(|(r, _)| r.track)
                    });
                    notify(Notice::Recorded(track.filter(|t| !t.events.is_empty())));
                }
            }
            Request::Record(..) | Request::Play(..) if hooks.is_none() => {
                // Do shell IPC before starting the playback clock or installing
                // hooks. A busy Explorer must not delay an emergency stop.
                tray.update(if matches!(request, Request::Record(..)) {
                    "Recording"
                } else {
                    "Playing"
                });
                let mut session = Active {
                    keys,
                    pressed: [false; 4],
                    window,
                    tray: tray.rect(),
                    recording: None,
                    diagnostics: None,
                    playing: None,
                    closing: false,
                };
                match &request {
                    Request::Record(count, raw, diagnostics) => {
                        last_recorded_count = 0;
                        raw_read_error_shown = false;
                        if !window.is_visible() {
                            window.show_from_tray();
                        }
                        let (desktop, monitors) = layout();
                        session.recording = Some((Recorder::new(desktop, monitors), count.clone()));
                        if *diagnostics {
                            match Diagnostics::start(window, *raw) {
                                Ok(d) => session.diagnostics = Some(d),
                                Err(error) => notify(Notice::Error(format!(
                                    "Cannot start input diagnostics: {error}"
                                ))),
                            }
                        }
                    }
                    Request::Play(_, _, control, _) => session.playing = Some(control.clone()),
                    _ => unreachable!(),
                }
                let raw_target =
                    matches!(request, Request::Record(_, true, _)).then(|| tray.hwnd());
                unbind();
                match Hooks::install(session, raw_target) {
                    Err(e) => notify(Notice::Finished(Err(format!(
                        "Cannot start input capture: {e}"
                    )))),
                    Ok(h) => {
                        hooks = Some(h);
                        if let Request::Play(blocks, opts, control, hide) = request {
                            let restore = hide && window.is_visible();
                            if restore {
                                window.show(SW_HIDE)
                            }
                            let c = control.clone();
                            // SAFETY: Capture the current queue ID before spawning.
                            let id = unsafe { GetCurrentThreadId() };
                            match thread::Builder::new()
                                .name("playback".into())
                                .spawn(move || {
                                    let result =
                                        playback::run(&mut WindowsInput, &c, &blocks, opts);
                                    post(id, FINISHED);
                                    result
                                }) {
                                Ok(thread) => {
                                    worker = Some(Worker {
                                        control,
                                        thread,
                                        restore,
                                    })
                                }
                                Err(e) => {
                                    hooks.take();
                                    if restore {
                                        window.show(SW_SHOWNA)
                                    }
                                    notify(Notice::Finished(Err(e.to_string())))
                                }
                            }
                        }
                    }
                }
            }
            _ => continue,
        }
        if hooks.is_none()
            && let Err(e) = bind(keys)
        {
            notify(Notice::Error(e))
        }
        if hooks.is_none() {
            tray.update("Idle");
        }
    }
    if let Some(w) = &worker {
        w.control.stop();
    }
    drop(hooks);
    if let Some(w) = worker {
        let _ = w.join(window);
    }
    unbind();
    // SAFETY: Remove only this thread's timer.
    unsafe {
        KillTimer(null_mut(), timer);
    }
}
