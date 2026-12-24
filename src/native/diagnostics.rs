//! Opt-in, local recording diagnostics. The independent polling thread only
//! counts mouse state transitions; it never stores key values, cursor positions,
//! window titles or application contents in the report.
use super::Window;
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::POINT,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
        },
        WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId},
    },
};

#[derive(Default)]
pub(super) struct Counters {
    pub timer_ticks: AtomicUsize,
    pub hook_mouse: AtomicUsize,
    pub hook_keyboard: AtomicUsize,
    pub raw_messages: AtomicUsize,
    pub raw_packets: AtomicUsize,
    pub raw_read_errors: AtomicUsize,
    pub raw_registration_checks: AtomicUsize,
    pub raw_rebinds: AtomicUsize,
    pub raw_registration_errors: AtomicUsize,
    pub mouse_candidates: AtomicUsize,
    pub button_candidates: AtomicUsize,
    pub filtered_mouse: AtomicUsize,
    pub filtered_buttons: AtomicUsize,
    pub stored_mouse: AtomicUsize,
    pub stored_buttons: AtomicUsize,
}

pub(super) fn bump(counter: &AtomicUsize) {
    counter.fetch_add(1, Ordering::Relaxed);
}

impl Counters {
    fn summary(&self) -> String {
        let read = |counter: &AtomicUsize| counter.load(Ordering::Relaxed);
        format!(
            "timer={} hook_mouse={} hook_keyboard={} raw_messages={} raw_packets={} raw_errors={} raw_checks={} raw_rebinds={} raw_registration_errors={} candidates={} button_edges={} filtered={} filtered_buttons={} stored={} stored_buttons={}",
            read(&self.timer_ticks),
            read(&self.hook_mouse),
            read(&self.hook_keyboard),
            read(&self.raw_messages),
            read(&self.raw_packets),
            read(&self.raw_read_errors),
            read(&self.raw_registration_checks),
            read(&self.raw_rebinds),
            read(&self.raw_registration_errors),
            read(&self.mouse_candidates),
            read(&self.button_candidates),
            read(&self.filtered_mouse),
            read(&self.filtered_buttons),
            read(&self.stored_mouse),
            read(&self.stored_buttons),
        )
    }
}

#[derive(Default)]
struct PollStats {
    ticks: usize,
    moves: usize,
    downs: usize,
    ups: usize,
    cursor_errors: usize,
    last_position: Option<(i32, i32)>,
    last_buttons: Option<[bool; 5]>,
}
impl PollStats {
    fn observe(&mut self, position: Option<(i32, i32)>, buttons: [bool; 5]) {
        self.ticks += 1;
        if let Some(position) = position {
            if self.last_position.is_some_and(|last| last != position) {
                self.moves += 1;
            }
        } else {
            self.cursor_errors += 1;
        }
        self.last_position = position;
        if let Some(last) = self.last_buttons {
            for (before, after) in last.into_iter().zip(buttons) {
                match (before, after) {
                    (false, true) => self.downs += 1,
                    (true, false) => self.ups += 1,
                    _ => {}
                }
            }
        }
        self.last_buttons = Some(buttons);
    }

    fn sample(&mut self, window: Window) -> (u32, &'static str) {
        let mut point = POINT::default();
        let mut pid = 0;
        // SAFETY: Read the current cursor and physical mouse button states.
        // No keyboard keys, coordinates or HWND values are written to the report.
        let (position, buttons, foreground) = unsafe {
            (
                (GetCursorPos(&mut point) != 0).then_some((point.x, point.y)),
                [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                    .map(|vk| GetAsyncKeyState(i32::from(vk)) < 0),
                GetForegroundWindow(),
            )
        };
        self.observe(position, buttons);
        let focus = if foreground.is_null() {
            "none"
        } else {
            // SAFETY: Retrieve only a numeric process ID for the current foreground HWND.
            unsafe { GetWindowThreadProcessId(foreground, &mut pid) };
            if window.owns(foreground) {
                "bacon"
            } else {
                "other"
            }
        };
        (pid, focus)
    }
}

pub(super) struct Diagnostics {
    pub counters: Arc<Counters>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<String>>,
}
impl Diagnostics {
    pub(super) fn start(window: Window, raw: bool) -> Result<Self, String> {
        let counters = Arc::new(Counters::default());
        let stop = Arc::new(AtomicBool::new(false));
        let c = counters.clone();
        let s = stop.clone();
        let worker = thread::Builder::new()
            .name("input-diagnostics".into())
            .spawn(move || {
                let start = Instant::now();
                let mut stats = PollStats::default();
                let mut rows = VecDeque::new();
                let mut last_focus = None;
                let mut last_row = start;
                let mut dropped_rows = 0;
                loop {
                    let focus = stats.sample(window);
                    let now = Instant::now();
                    let finishing = s.load(Ordering::Acquire);
                    if finishing
                        || last_focus != Some(focus)
                        || now.duration_since(last_row) >= Duration::from_secs(1)
                    {
                        if rows.len() == 240 {
                            rows.pop_front();
                            dropped_rows += 1;
                        }
                        rows.push_back(format!(
                            "t={}ms focus={} pid={} poll_ticks={} poll_moves={} poll_down={} poll_up={} cursor_errors={} {}",
                            now.duration_since(start).as_millis(),
                            focus.1,
                            focus.0,
                            stats.ticks,
                            stats.moves,
                            stats.downs,
                            stats.ups,
                            stats.cursor_errors,
                            c.summary(),
                        ));
                        last_focus = Some(focus);
                        last_row = now;
                    }
                    if finishing {
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                let mode = if raw { "raw mouse" } else { "mouse hook" };
                format!(
                    "Bacon Task input diagnostics\nmode={mode}\nCounts are cumulative; polling samples may miss very short clicks. No key values, coordinates or window titles are logged.\nomitted_old_rows={dropped_rows}\n{}",
                    rows.into_iter().collect::<Vec<_>>().join("\n"),
                )
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            counters,
            stop,
            worker: Some(worker),
        })
    }

    pub(super) fn finish(mut self) -> String {
        self.stop.store(true, Ordering::Release);
        self.worker
            .take()
            .and_then(|w| w.join().ok())
            .unwrap_or_else(|| "Input diagnostic worker failed.".into())
    }
}
impl Drop for Diagnostics {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[test]
fn polling_counts_only_transitions_and_cursor_changes() {
    let mut stats = PollStats::default();
    let mut buttons = [false; 5];
    stats.observe(Some((10, 10)), buttons);
    buttons[0] = true;
    stats.observe(Some((20, 10)), buttons);
    stats.observe(Some((20, 10)), buttons);
    buttons[0] = false;
    stats.observe(Some((20, 10)), buttons);
    stats.observe(None, buttons);
    assert_eq!(
        (
            stats.ticks,
            stats.moves,
            stats.downs,
            stats.ups,
            stats.cursor_errors
        ),
        (5, 1, 1, 1, 1)
    );
}
