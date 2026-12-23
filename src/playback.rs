use crate::{
    config::Options,
    sequence::{Action, Block, Cycle, Delay, Screen, Step, Track, Watcher},
    vision::Pattern,
};
use std::{
    sync::{Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Idle,
    Recording,
    Playing,
    Paused,
    Waiting,
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub state: State,
    pub elapsed: Duration,
    pub left: Duration,
    pub done: u64,
    pub total: Option<u32>,
    pub fraction: f32,
    pub name: String,
}

struct Clock {
    origin: Instant,
    paused: Option<Instant>,
    stopped: bool,
    wait_until: Duration,
    progress: Progress,
}
impl Clock {
    fn elapsed(&self) -> Duration {
        self.paused
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(self.origin)
    }
}

/// No calls to SendInput, file I/O or egui occur while the gate is locked.
pub struct Control {
    inner: Mutex<Clock>,
    wake: Condvar,
}
impl Control {
    pub fn new(options: Options, name: String) -> Self {
        Self {
            inner: Mutex::new(Clock {
                origin: Instant::now(),
                stopped: false,
                paused: None,
                wait_until: Duration::ZERO,
                progress: Progress {
                    state: State::Playing,
                    total: (!options.forever).then_some(options.cycles),
                    name,
                    ..Default::default()
                },
            }),
            wake: Condvar::new(),
        }
    }
    fn lock(&self) -> MutexGuard<'_, Clock> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn stop(&self) {
        let mut clock = self.lock();
        clock.stopped = true;
        clock.paused.get_or_insert_with(Instant::now);
        self.wake.notify_all();
    }
    pub fn toggle(&self) {
        let mut c = self.lock();
        if c.stopped {
            return;
        }
        if let Some(start) = c.paused.take() {
            c.origin += start.elapsed();
        } else {
            c.paused = Some(Instant::now());
        }
        self.wake.notify_all();
    }
    pub fn snapshot(&self) -> Progress {
        let c = self.lock();
        let mut p = c.progress.clone();
        p.elapsed = c.elapsed();
        p.left = c.wait_until.saturating_sub(p.elapsed);
        if c.paused.is_some() {
            p.state = State::Paused;
        }
        p
    }
    fn wait(&self, until: Duration) -> bool {
        let mut c = self.lock();
        loop {
            if c.stopped {
                return false;
            }
            if c.paused.is_some() {
                c = self.wake.wait(c).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            let left = until.saturating_sub(c.elapsed());
            if left.is_zero() {
                return true;
            }
            c = self
                .wake
                .wait_timeout(c, left.min(Duration::from_secs(3600)))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
    fn gap(&self, seconds: u64) -> bool {
        if seconds == 0 {
            return self.wait(Duration::ZERO);
        }
        let until = {
            let mut c = self.lock();
            c.progress.state = State::Waiting;
            c.wait_until = c.elapsed() + Duration::from_secs(seconds);
            c.wait_until
        };
        let ok = self.wait(until);
        self.lock().progress.state = State::Playing;
        ok
    }
}

pub trait Output {
    fn send(&mut self, action: Action, desktop: Screen, cleanup: bool) -> Result<(), String>;

    fn image(&mut self, rect: Screen) -> Result<Vec<u8>, String> {
        crate::vision::sample(rect)
    }

    fn text(&mut self, rect: Screen) -> Result<String, String> {
        crate::vision::read_text(rect)
    }

    fn screen_text(&mut self, rect: Screen) -> Result<String, String> {
        crate::vision::read_screen_text(rect)
    }
}

fn same(a: Action, b: Action) -> bool {
    match (a, b) {
        (Action::Button { button: a, .. }, Action::Button { button: b, .. }) => a == b,
        (
            Action::Key {
                vk: a,
                scan: s,
                extended: x,
                ..
            },
            Action::Key {
                vk: b,
                scan: t,
                extended: y,
                ..
            },
        ) => (a, s, x) == (b, t, y),
        _ => false,
    }
}

/// A key only becomes ours after successful injection. Pending releases survive
/// errors and are retried on unwind. Mouse cleanup must not move the cursor.
struct Held<'a, O: Output> {
    output: &'a mut O,
    up: Vec<Action>,
    desktop: Screen,
}
impl<O: Output> Held<'_, O> {
    fn emit(&mut self, action: Action) -> Result<(), String> {
        let mut release = action;
        let down = match &mut release {
            Action::Key { down, .. } | Action::Button { down, .. } => {
                std::mem::replace(down, false)
            }
            _ => return self.output.send(action, self.desktop, false),
        };
        let index = self.up.iter().position(|&a| same(a, action));
        if !down && index.is_none() {
            return Ok(());
        }
        self.output.send(action, self.desktop, false)?;
        if down && index.is_none() {
            self.up.push(release)
        } else if !down && let Some(i) = index {
            self.up.remove(i);
        }
        Ok(())
    }
    fn clear(&mut self) -> Result<(), String> {
        let mut failure = None;
        for i in (0..self.up.len()).rev() {
            match self.output.send(self.up[i], self.desktop, true) {
                Ok(()) => {
                    self.up.remove(i);
                }
                Err(e) => failure = Some(e),
            }
        }
        failure.map_or(Ok(()), Err)
    }
}
impl<O: Output> Drop for Held<'_, O> {
    fn drop(&mut self) {
        let _ = self.clear();
    }
}

fn play_track<O: Output>(
    out: &mut O,
    control: &Control,
    t: &Track,
    speed: f32,
    offset: u64,
    total: u64,
) -> Result<bool, String> {
    let mut keys = Held {
        output: out,
        desktop: t.desktop,
        up: vec![],
    };
    let start = control.lock().elapsed();
    let mut us = 0_u128;
    for (i, event) in t.events.iter().enumerate() {
        us += u128::from(event.delay_us);
        // Accumulate in recording time, scale once per absolute deadline.
        let target = start + scaled_duration(us, speed);
        if !control.wait(target) {
            keys.clear()?;
            return Ok(false);
        }
        keys.emit(event.action)?;
        if total != 0 {
            control.lock().progress.fraction = (offset + i as u64 + 1) as f32 / total as f32;
        }
    }
    keys.clear()?;
    // Even a manually authored zero-duration infinite loop must yield the CPU.
    Ok(control.wait(start + Duration::from_millis(1)))
}

/// Use one fresh OCR result per monitor for all rules in a polling sweep.
fn condition_matches<O: Output>(
    out: &mut O,
    pattern: &Pattern,
    screens: &mut Vec<(Screen, String)>,
) -> Result<bool, String> {
    if let Some(expected) = &pattern.text {
        if pattern.full_screen {
            if let Some((_, text)) = screens.iter().find(|(rect, _)| *rect == pattern.rect) {
                return Ok(crate::ocr::matches(expected, text));
            }
            let text = out.screen_text(pattern.rect)?;
            let matched = crate::ocr::matches(expected, &text);
            screens.push((pattern.rect, text));
            Ok(matched)
        } else {
            Ok(crate::ocr::matches(expected, &out.text(pattern.rect)?))
        }
    } else {
        Ok(pattern.matches(&out.image(pattern.rect)?))
    }
}

/// Poll only during a visual wait, using the existing interruptible clock.
fn wait_image<O: Output>(
    out: &mut O,
    control: &Control,
    target: &Pattern,
    timeout: Delay,
    watchers: &[Watcher],
    speed: f32,
) -> Result<bool, String> {
    let end = control.lock().elapsed() + Duration::from_secs(timeout.seconds());
    let mut retries = vec![0_u8; watchers.len()];
    let mut target_seen = false;
    let mut full_candidate = None;
    let poll_interval = if target.full_screen
        || watchers
            .iter()
            .any(|w| w.pattern.as_ref().is_some_and(|p| p.full_screen))
    {
        Duration::from_secs(3)
    } else {
        Duration::from_secs(1)
    };
    loop {
        if !control.wait(Duration::ZERO) {
            return Ok(false);
        }
        let now = {
            let mut c = control.lock();
            c.progress.state = State::Waiting;
            c.progress.name = if target.full_screen {
                "Waiting for full-screen OCR".into()
            } else if target.text.is_some() {
                "Waiting for text".into()
            } else {
                "Waiting for image".into()
            };
            c.wait_until = end;
            c.elapsed()
        };
        if now >= end {
            return Err("Visual wait timed out; playback stopped.".into());
        }
        let mut recovered = false;
        let mut pending_full = None;
        let mut screens = vec![];
        for (i, watcher) in watchers.iter().enumerate() {
            let pattern = watcher
                .pattern
                .as_ref()
                .ok_or("Missing watcher condition.")?;
            let matching = condition_matches(out, pattern, &mut screens)?;
            if !control.wait(Duration::ZERO) {
                return Ok(false);
            }
            if control.lock().elapsed() >= end {
                return Err("Visual wait timed out; playback stopped.".into());
            }
            if !matching {
                continue;
            }
            // Full-screen rules confirm on the next fresh polling sweep.
            // Do not advance to the goal when a possible popup is present.
            if pattern.full_screen {
                if full_candidate != Some(i) {
                    pending_full = Some(i);
                    break;
                }
            } else {
                // A regional condition must also match a second frame.
                if !control.wait(now + Duration::from_millis(300)) {
                    return Ok(false);
                }
                if control.lock().elapsed() >= end {
                    return Err("Visual wait timed out; playback stopped.".into());
                }
                let confirmed = condition_matches(out, pattern, &mut screens)?;
                if !control.wait(Duration::ZERO) {
                    return Ok(false);
                }
                if control.lock().elapsed() >= end {
                    return Err("Visual wait timed out; playback stopped.".into());
                }
                if !confirmed {
                    continue;
                }
            }
            if retries[i] >= 3 {
                return Err("Watcher retry limit reached; playback stopped.".into());
            }
            retries[i] += 1;
            let track = watcher.recovery.as_ref().ok_or("Missing recovery macro.")?;
            {
                let mut c = control.lock();
                c.progress.name = "Watcher recovery".into();
                c.progress.state = State::Playing;
            }
            if !play_track(out, control, track, speed, 0, 0)? {
                return Ok(false);
            }
            target_seen = false;
            recovered = true;
            break;
        }
        full_candidate = pending_full;
        if pending_full.is_some() {
            target_seen = false;
        } else if !recovered {
            let seen = condition_matches(out, target, &mut screens)?;
            if !control.wait(Duration::ZERO) {
                return Ok(false);
            }
            if control.lock().elapsed() >= end {
                return Err("Visual wait timed out; playback stopped.".into());
            }
            if seen && target_seen {
                control.lock().progress.state = State::Playing;
                return Ok(true);
            }
            target_seen = seen;
        }
        let next = (control.lock().elapsed() + poll_interval).min(end);
        if !control.wait(next) {
            return Ok(false);
        }
    }
}

fn scaled_duration(us: u128, speed: f32) -> Duration {
    // All supported rates are exact multiples of 0.25.
    let ns = us * 4000 / (speed * 4.) as u128;
    Duration::new((ns / 1_000_000_000) as u64, (ns % 1_000_000_000) as u32)
}

pub fn run<O: Output>(
    out: &mut O,
    control: &Control,
    blocks: &[Block],
    options: Options,
) -> Result<(), String> {
    let cycle = Cycle::new(blocks)?;
    if !control.gap(options.start_s.into()) {
        return Ok(());
    }
    let mut done = 0u64;
    loop {
        let mut offset = 0;
        for step in cycle.steps() {
            match step {
                Step::Wait(seconds) => {
                    if !control.gap(seconds) {
                        return Ok(());
                    }
                }
                Step::WaitImage(pattern, timeout, watchers) => {
                    if !wait_image(out, control, pattern, timeout, watchers, options.speed)? {
                        return Ok(());
                    }
                }
                Step::Play(name, track) => {
                    name.clone_into(&mut control.lock().progress.name);
                    if !play_track(
                        out,
                        control,
                        track,
                        options.speed,
                        offset,
                        cycle.event_count,
                    )? {
                        return Ok(());
                    }
                    offset += track.events.len() as u64;
                }
            }
        }
        done = done.saturating_add(1);
        {
            let mut c = control.lock();
            c.progress.done = done;
            c.progress.fraction = 0.;
        }
        if !options.forever && done >= u64::from(options.cycles) {
            return Ok(());
        }
        if !control.gap(options.gap.seconds()) {
            return Ok(());
        }
    }
}

#[test]
fn all_speeds_scale_deadlines_without_rounding_each_event() {
    for (speed, ms) in crate::config::SPEEDS
        .into_iter()
        .zip([6000, 3000, 1500, 1000, 750, 300])
    {
        assert_eq!(scaled_duration(1_500_000, speed), Duration::from_millis(ms));
    }
    assert_eq!(scaled_duration(1, 1.5), Duration::from_nanos(666));
}

#[test]
fn wait_image_matches_and_respects_emergency_stop() {
    struct Fake(Vec<u8>);
    impl Output for Fake {
        fn send(&mut self, _: Action, _: Screen, _: bool) -> Result<(), String> {
            panic!("Visual wait must not inject input without a watcher.")
        }
        fn image(&mut self, _: Screen) -> Result<Vec<u8>, String> {
            Ok(self.0.clone())
        }
    }
    let mut rgb = vec![40; 96 / 4 * (64 / 4) * 3];
    let len = rgb.len();
    rgb[len / 2..].fill(220);
    let pattern = Pattern {
        rect: Screen {
            x: 0,
            y: 0,
            width: 96,
            height: 64,
        },
        rgb: rgb.clone(),
        text: None,
        full_screen: false,
    };
    let timeout = Delay {
        value: 3,
        unit: crate::sequence::Unit::Seconds,
    };
    let c = Control::new(Options::default(), "test".into());
    assert!(wait_image(&mut Fake(rgb.clone()), &c, &pattern, timeout, &[], 1.0).unwrap());
    c.stop();
    assert!(!wait_image(&mut Fake(rgb), &c, &pattern, timeout, &[], 1.0).unwrap());
}

#[test]
fn watcher_replays_once_then_continues_to_goal() {
    struct Fake {
        popup: Vec<u8>,
        goal: Vec<u8>,
        recovered: bool,
        sends: usize,
    }
    impl Output for Fake {
        fn send(&mut self, _: Action, _: Screen, _: bool) -> Result<(), String> {
            self.recovered = true;
            self.sends += 1;
            Ok(())
        }
        fn image(&mut self, rect: Screen) -> Result<Vec<u8>, String> {
            Ok(if rect.x == 0 && !self.recovered {
                self.popup.clone()
            } else if rect.x == 96 && self.recovered {
                self.goal.clone()
            } else {
                vec![0; self.goal.len()]
            })
        }
    }
    let mut popup = vec![40; 96 / 4 * (64 / 4) * 3];
    let len = popup.len();
    popup[len / 2..].fill(220);
    let goal: Vec<u8> = popup.iter().map(|&v| 255 - v).collect();
    let popup_rect = Screen {
        x: 0,
        y: 0,
        width: 96,
        height: 64,
    };
    let goal_rect = Screen {
        x: 96,
        ..popup_rect
    };
    let watcher = Watcher {
        pattern: Some(Pattern {
            rect: popup_rect,
            rgb: popup.clone(),
            text: None,
            full_screen: false,
        }),
        recovery: Some(std::sync::Arc::new(Track {
            desktop: popup_rect,
            monitors: vec![popup_rect],
            events: vec![crate::sequence::Event {
                delay_us: 0,
                action: Action::Move { x: 1, y: 1 },
            }],
        })),
    };
    let target = Pattern {
        rect: goal_rect,
        rgb: goal.clone(),
        text: None,
        full_screen: false,
    };
    let mut out = Fake {
        popup,
        goal,
        recovered: false,
        sends: 0,
    };
    let c = Control::new(Options::default(), "test".into());
    let timeout = Delay {
        value: 10,
        unit: crate::sequence::Unit::Seconds,
    };
    assert!(wait_image(&mut out, &c, &target, timeout, &[watcher], 1.0).unwrap());
    assert_eq!(out.sends, 1);
}

#[test]
fn text_condition_uses_ocr_instead_of_image() {
    struct Fake;
    impl Output for Fake {
        fn send(&mut self, _: Action, _: Screen, _: bool) -> Result<(), String> {
            panic!("Unexpected input")
        }
        fn image(&mut self, _: Screen) -> Result<Vec<u8>, String> {
            panic!("Text condition should not compare pixels")
        }
        fn text(&mut self, _: Screen) -> Result<String, String> {
            Ok("LEVEL\nUP 125".into())
        }
    }
    let pattern = Pattern {
        rect: Screen {
            x: 0,
            y: 0,
            width: crate::vision::TEXT_WIDTH,
            height: crate::vision::TEXT_HEIGHT,
        },
        rgb: vec![],
        text: Some("Level Up".into()),
        full_screen: false,
    };
    assert!(pattern.valid());
    assert!(condition_matches(&mut Fake, &pattern, &mut vec![]).unwrap());
}

#[test]
fn full_screen_conditions_share_one_scan_per_monitor() {
    struct Fake(usize);
    impl Output for Fake {
        fn send(&mut self, _: Action, _: Screen, _: bool) -> Result<(), String> {
            panic!("Unexpected input")
        }
        fn screen_text(&mut self, _: Screen) -> Result<String, String> {
            self.0 += 1;
            Ok("LEVEL UP 125 VICTORY".into())
        }
    }
    let mut out = Fake(0);
    let mut target = Pattern {
        rect: Screen {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        rgb: vec![],
        text: Some("VICTORY".into()),
        full_screen: true,
    };
    let mut popup = target.clone();
    popup.text = Some("LEVEL UP".into());
    let mut screens = vec![];
    assert!(condition_matches(&mut out, &target, &mut screens).unwrap());
    assert!(condition_matches(&mut out, &popup, &mut screens).unwrap());
    assert_eq!(out.0, 1);
    target.rect.x = 1920;
    assert!(condition_matches(&mut out, &target, &mut screens).unwrap());
    assert_eq!(out.0, 2);
    screens.clear();
    assert!(condition_matches(&mut out, &popup, &mut screens).unwrap());
    assert_eq!(out.0, 3);
}

#[test]
fn full_screen_watcher_confirms_before_goal_and_reuses_scan() {
    #[derive(Default)]
    struct Fake {
        scans: usize,
        sends: usize,
    }
    impl Output for Fake {
        fn send(&mut self, _: Action, _: Screen, _: bool) -> Result<(), String> {
            self.sends += 1;
            Ok(())
        }
        fn screen_text(&mut self, _: Screen) -> Result<String, String> {
            self.scans += 1;
            Ok(if self.sends == 0 {
                "LEVEL UP VICTORY"
            } else {
                "VICTORY"
            }
            .into())
        }
    }
    let rect = Screen {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    let target = Pattern {
        rect,
        rgb: vec![],
        text: Some("VICTORY".into()),
        full_screen: true,
    };
    let watcher = Watcher {
        pattern: Some(Pattern {
            text: Some("LEVEL UP".into()),
            ..target.clone()
        }),
        recovery: Some(std::sync::Arc::new(Track {
            desktop: rect,
            monitors: vec![rect],
            events: vec![crate::sequence::Event {
                delay_us: 0,
                action: Action::Move { x: 1, y: 1 },
            }],
        })),
    };
    let mut out = Fake::default();
    let control = Control::new(Options::default(), "test".into());
    let timeout = Delay {
        value: 20,
        unit: crate::sequence::Unit::Seconds,
    };
    assert!(wait_image(&mut out, &control, &target, timeout, &[watcher], 1.0).unwrap());
    assert_eq!(out.sends, 1);
    assert_eq!(out.scans, 4);
}
