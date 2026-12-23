use crate::vision::Pattern;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const VERSION: u32 = 4;
pub const MAX_EVENTS: usize = 1_000_000;
pub const MAX_BLOCKS: usize = 1024;
pub const MAX_REPEAT: u32 = 999_999;
const MAX_DELTA_US: u64 = 365 * 86_400_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Screen {
    pub fn contains(self, x: i32, y: i32) -> bool {
        (0..i64::from(self.width)).contains(&(i64::from(x) - i64::from(self.x)))
            && (0..i64::from(self.height)).contains(&(i64::from(y) - i64::from(self.y)))
    }

    pub fn valid(self) -> bool {
        (1..=1_000_000).contains(&self.width)
            && (1..=1_000_000).contains(&self.height)
            && self.x.checked_add(self.width).is_some()
            && self.y.checked_add(self.height).is_some()
    }

    /// Map recorded physical pixels into the inclusive SendInput virtual desktop range.
    #[cfg(any(windows, test))]
    pub fn absolute(self, x: i32, y: i32) -> (i32, i32) {
        let map = |v: i32, origin: i32, n: i32| {
            let px = i64::from(v) - i64::from(origin);
            let size = i64::from(n).max(1);
            // Choose the middle of the pixel's normalized interval. Rounding
            // a pixel boundary can move clicks one pixel to the left or up.
            if px <= 0 {
                0
            } else if px >= size - 1 {
                65535
            } else {
                ((px * 65536 + 32768) / size) as i32
            }
        };
        (map(x, self.x, self.width), map(y, self.y, self.height))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    Left,
    Middle,
    Right,
    X1,
    X2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Move {
        x: i32,
        y: i32,
    },
    Button {
        x: i32,
        y: i32,
        button: Button,
        down: bool,
    },
    Wheel {
        x: i32,
        y: i32,
        horizontal: bool,
        delta: i16,
    },
    Key {
        vk: u16,
        scan: u16,
        extended: bool,
        down: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub delay_us: u64,
    pub action: Action,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub desktop: Screen,
    pub monitors: Vec<Screen>,
    pub events: Vec<Event>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    #[default]
    Seconds,
    Minutes,
    Hours,
}
impl Unit {
    pub const ALL: [Self; 3] = [Self::Seconds, Self::Minutes, Self::Hours];
    pub fn label(self) -> &'static str {
        match self {
            Self::Seconds => "sec",
            Self::Minutes => "min",
            Self::Hours => "hr",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Delay {
    pub value: u32,
    pub unit: Unit,
}
impl Delay {
    pub fn seconds(self) -> u64 {
        u64::from(self.value)
            * match self.unit {
                Unit::Seconds => 1,
                Unit::Minutes => 60,
                Unit::Hours => 3600,
            }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Watcher {
    pub pattern: Option<Pattern>,
    pub recovery: Option<Arc<Track>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Block {
    Play {
        name: String,
        track: Arc<Track>,
    },
    Wait {
        duration: Delay,
    },
    WaitImage {
        pattern: Option<Pattern>,
        timeout: Delay,
        watchers: Vec<Watcher>,
    },
    Repeat {
        name: String,
        track: Arc<Track>,
        count: u32,
    },
}

impl Block {
    pub fn track(&self) -> Option<&Arc<Track>> {
        match self {
            Self::Play { track, .. } | Self::Repeat { track, .. } => Some(track),
            _ => None,
        }
    }
    pub fn tracks(&self) -> impl Iterator<Item = &Arc<Track>> {
        let watchers = match self {
            Self::WaitImage { watchers, .. } => watchers.as_slice(),
            _ => &[],
        };
        self.track()
            .into_iter()
            .chain(watchers.iter().filter_map(|w| w.recovery.as_ref()))
    }
    pub fn count(&self) -> u32 {
        match self {
            Self::Repeat { count, .. } => *count,
            _ => 1,
        }
    }
    fn validate(&self) -> Result<usize, String> {
        match self {
            Self::Play { name, track } | Self::Repeat { name, track, .. } => {
                if !valid_name(name) || !(1..=MAX_REPEAT).contains(&self.count()) {
                    return Err("Invalid block name or repeat count.".into());
                }
                check_track(track)
            }
            Self::Wait { duration } if (1..=MAX_REPEAT).contains(&duration.value) => Ok(0),
            Self::WaitImage {
                pattern,
                timeout,
                watchers,
            } => {
                if !pattern.as_ref().is_some_and(Pattern::valid)
                    || !(1..=86400).contains(&timeout.seconds())
                    || watchers.len() > 4
                {
                    return Err(
                        "Capture an image or configure OCR text, and set a timeout up to 24 hours."
                            .into(),
                    );
                }
                let mut total = 0;
                for watcher in watchers {
                    if !watcher.pattern.as_ref().is_some_and(Pattern::valid) {
                        return Err(
                            "Capture an image or configure OCR text for every watcher.".into()
                        );
                    }
                    total += check_track(
                        watcher
                            .recovery
                            .as_ref()
                            .ok_or("Choose a recovery macro.")?,
                    )?;
                }
                Ok(total)
            }
            _ => Err("Invalid wait duration.".into()),
        }
    }
}

/// One pass over a document. Blocks share immutable tracks and repeats are
/// expanded only as the playback worker requests the next step.
pub struct Cycle<'a> {
    blocks: &'a [Block],
    pub event_count: u64,
}

pub enum Step<'a> {
    Wait(u64),
    WaitImage(&'a Pattern, Delay, &'a [Watcher]),
    Play(&'a str, &'a Track),
}

impl<'a> Cycle<'a> {
    pub fn new(blocks: &'a [Block]) -> Result<Self, String> {
        let event_count = blocks
            .iter()
            .map(|block| {
                block.track().map_or(0, |t| t.events.len() as u64) * u64::from(block.count())
            })
            .sum();
        for block in blocks {
            if matches!(block, Block::WaitImage { .. }) {
                block.validate()?;
            }
        }
        if event_count == 0 {
            return Err("Add a macro before playing.".into());
        }
        Ok(Self {
            blocks,
            event_count,
        })
    }

    pub fn steps(&self) -> impl Iterator<Item = Step<'a>> {
        self.blocks.iter().flat_map(|block| {
            (0..block.count()).map(move |_| match block {
                Block::Wait { duration } => Step::Wait(duration.seconds()),
                Block::WaitImage {
                    pattern,
                    timeout,
                    watchers,
                } => Step::WaitImage(
                    pattern.as_ref().expect("validated template"),
                    *timeout,
                    watchers,
                ),
                Block::Play { name, track } | Block::Repeat { name, track, .. } => {
                    Step::Play(name, track)
                }
            })
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
// External tags let Serde select a variant before reading potentially large event lists.
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Content {
    Macro { track: Arc<Track> },
    Sequence { blocks: Vec<Block> },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub version: u32,
    pub name: String,
    pub created_unix_s: u64,
    pub content: Content,
}
fn valid_name(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}
fn check_track(t: &Track) -> Result<usize, String> {
    if !t.desktop.valid()
        || t.monitors.is_empty()
        || t.monitors.len() > 128
        || t.monitors.iter().any(|m| {
            !m.valid()
                || !t.desktop.contains(m.x, m.y)
                || !t.desktop.contains(m.x + m.width - 1, m.y + m.height - 1)
        })
    {
        return Err("Invalid monitor layout.".into());
    }
    if t.events.is_empty() || t.events.len() > MAX_EVENTS {
        return Err("Invalid recording length.".into());
    }
    for e in &t.events {
        let valid = match e.action {
            // For VK_PACKET the scan field holds a UTF-16 code unit.
            Action::Key { vk, scan, .. } => {
                (1..=254).contains(&vk) && (vk == 0xe7 || scan <= 0x1ff)
            }
            Action::Wheel { delta: 0, .. } => false,
            Action::Move { x, y } | Action::Button { x, y, .. } | Action::Wheel { x, y, .. } => {
                t.desktop.contains(x, y)
            }
        };
        if !valid || e.delay_us > MAX_DELTA_US {
            return Err("Invalid key, coordinate or event delay.".into());
        }
    }
    Ok(t.events.len())
}
impl Document {
    pub fn new(name: &str, content: Content) -> Self {
        Self {
            version: VERSION,
            name: name.into(),
            created_unix_s: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            content,
        }
    }
    pub fn blocks(&self) -> Vec<Block> {
        match &self.content {
            Content::Macro { track } => vec![Block::Play {
                name: self.name.clone(),
                track: track.clone(),
            }],
            Content::Sequence { blocks } => blocks.clone(),
        }
    }
    pub fn events(&self) -> usize {
        match &self.content {
            Content::Macro { track } => track.events.len(),
            Content::Sequence { blocks } => blocks
                .iter()
                .filter_map(Block::track)
                .map(|t| t.events.len())
                .sum(),
        }
    }
    pub fn ready(&self) -> bool {
        valid_name(&self.name) && (1..=MAX_EVENTS).contains(&self.events())
    }
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=VERSION).contains(&self.version) {
            return Err(format!(
                "Unsupported file version {}. Expected {VERSION}.",
                self.version
            ));
        }
        if !valid_name(&self.name) {
            return Err("Enter a valid document name.".into());
        }
        match &self.content {
            Content::Macro { track } => {
                check_track(track)?;
            }
            Content::Sequence { blocks } => {
                if blocks.is_empty() || blocks.len() > MAX_BLOCKS {
                    return Err("Invalid sequence length.".into());
                }
                let mut total = 0;
                for block in blocks {
                    if self.version == 1 && matches!(block, Block::WaitImage { .. }) {
                        return Err("Visual waits require document version 2.".into());
                    }
                    if self.version < 3
                        && let Block::WaitImage {
                            pattern, watchers, ..
                        } = block
                        && (pattern.as_ref().is_some_and(|p| p.text.is_some())
                            || watchers
                                .iter()
                                .any(|w| w.pattern.as_ref().is_some_and(|p| p.text.is_some())))
                    {
                        return Err("OCR waits require document version 3.".into());
                    }
                    if self.version < 4
                        && let Block::WaitImage {
                            pattern, watchers, ..
                        } = block
                        && (pattern.as_ref().is_some_and(|p| p.full_screen)
                            || watchers
                                .iter()
                                .any(|w| w.pattern.as_ref().is_some_and(|p| p.full_screen)))
                    {
                        return Err("Full-screen OCR requires document version 4.".into());
                    }
                    total += block.validate()?;
                }
                if !(1..=MAX_EVENTS).contains(&total) {
                    return Err("Add a macro. Limit: 1,000,000 stored events.".into());
                }
            }
        }
        Ok(())
    }
}
