use crate::sequence::{Delay, MAX_REPEAT};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const SPEEDS: [f32; 6] = [0.25, 0.5, 1.0, 1.5, 2.0, 5.0];

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub cycles: u32,
    pub forever: bool,
    pub gap: Delay,
    pub speed: f32,
    pub start_s: u32,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            cycles: 1,
            forever: false,
            gap: Delay::default(),
            speed: 1.,
            start_s: 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub options: Options,
    pub hotkeys: [u8; 4],
    pub pinned: bool,
    pub opacity: u8,
    pub compact: bool,
    pub tray: bool,
    pub hide_on_play: bool,
    pub raw_mouse: bool,
    pub input_diagnostics: bool,
    pub recent: Vec<PathBuf>,
    pub position: Option<[i32; 2]>,
    pub size: [f32; 2],
}
impl Default for Config {
    fn default() -> Self {
        Self {
            options: Options::default(),
            hotkeys: [8, 9, 10, 12],
            pinned: false,
            opacity: 100,
            compact: false,
            tray: true,
            hide_on_play: false,
            raw_mouse: false,
            input_diagnostics: false,
            recent: vec![],
            position: None,
            size: [548., 486.],
        }
    }
}
impl Config {
    pub fn sanitize(&mut self) {
        self.opacity = self.opacity.clamp(50, 100);
        self.options.cycles = self.options.cycles.clamp(1, MAX_REPEAT);
        self.options.gap.value = self.options.gap.value.min(MAX_REPEAT);
        self.options.start_s = self.options.start_s.min(86400);
        if !SPEEDS.contains(&self.options.speed) {
            self.options.speed = 1.;
        }
        if crate::hotkeys::validate(self.hotkeys).is_err() {
            self.hotkeys = Self::default().hotkeys;
        }
        self.recent.truncate(8);
        self.size[0] = self.size[0].clamp(512., 1800.);
        self.size[1] = self.size[1].clamp(454., 1300.);
    }
    pub fn touch(&mut self, path: PathBuf) {
        self.recent.retain(|p| p != &path);
        self.recent.insert(0, path);
        self.recent.truncate(8);
    }
}
