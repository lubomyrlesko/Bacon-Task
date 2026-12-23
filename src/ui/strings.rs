//! English UI strings. Keep the primary controls in one locale table.
use crate::playback::State;
pub struct Labels {
    pub states: [&'static str; 5],
    pub controls: [&'static str; 5],
    pub open: &'static str,
    pub save: &'static str,
    pub settings: &'static str,
    pub pin: &'static str,
    pub sequence: &'static str,
    pub privacy: &'static str,
    pub compact: &'static str,
}
pub const EN: Labels = Labels {
    states: ["Idle", "Recording", "Playing", "Paused", "Waiting"],
    controls: ["Record", "Play", "Pause", "Stop", "Resume"],
    open: "Open macro or sequence",
    save: "Save as .bacon",
    settings: "Settings",
    pin: "Always on top",
    sequence: "Sequence editor",
    privacy: "Recordings may contain passwords and other sensitive keystrokes.",
    compact: "Compact mode",
};
impl Labels {
    pub fn status(&self, s: State) -> &'static str {
        self.states[s as usize]
    }
}
