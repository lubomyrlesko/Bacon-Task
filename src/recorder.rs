use crate::sequence::{Action, Button, Event, MAX_EVENTS, Screen, Track};
use std::{collections::HashSet, time::Instant};

pub struct Recorder {
    last: Instant,
    pub track: Track,
    held: HashSet<(u16, u16, bool)>,
    buttons: HashSet<Button>,
}
impl Recorder {
    pub fn new(desktop: Screen, monitors: Vec<Screen>) -> Self {
        Self {
            last: Instant::now(),
            track: Track {
                desktop,
                monitors,
                events: Vec::with_capacity(4096),
            },
            held: HashSet::new(),
            buttons: HashSet::new(),
        }
    }

    // Ignore releases from keys/buttons that were already down before Record.
    pub fn push(&mut self, action: Action, now: Instant) -> bool {
        match action {
            Action::Key {
                vk,
                scan,
                extended,
                down,
            } => {
                if down {
                    self.held.insert((vk, scan, extended));
                } else if !self.held.remove(&(vk, scan, extended)) {
                    return true;
                }
            }
            Action::Button { button, down, .. } => {
                if down {
                    self.buttons.insert(button);
                } else if !self.buttons.remove(&button) {
                    return true;
                }
            }
            _ => {}
        }
        let delay_us = now.saturating_duration_since(self.last).as_micros() as u64;
        // Carry sub-microsecond remainders into subsequent events.
        self.last += std::time::Duration::from_micros(delay_us);
        self.track.events.push(Event { delay_us, action });
        self.track.events.len() < MAX_EVENTS
    }
    pub fn dragging(&self) -> bool {
        !self.buttons.is_empty()
    }
}
