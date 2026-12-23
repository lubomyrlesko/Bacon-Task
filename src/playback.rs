use crate::{
    config::Options,
    sequence::{Action, Block, Cycle, Screen, Step, Track},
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
        control.lock().progress.fraction = (offset + i as u64 + 1) as f32 / total as f32;
    }
    keys.clear()?;
    // Even a manually authored zero-duration infinite loop must yield the CPU.
    Ok(control.wait(start + Duration::from_millis(1)))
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
