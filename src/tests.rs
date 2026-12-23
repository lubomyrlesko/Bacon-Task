use crate::{
    config::{Config, Options},
    hotkeys::{self, Command},
    playback::{self, Control, Output, State},
    recorder::Recorder,
    sequence::*,
    storage,
};
use std::{
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

const DESKTOP: Screen = Screen {
    x: -1920,
    y: -100,
    width: 3840,
    height: 1180,
};
const DOWN: Action = Action::Key {
    vk: 65,
    scan: 30,
    extended: false,
    down: true,
};
const UP: Action = Action::Key {
    vk: 65,
    scan: 30,
    extended: false,
    down: false,
};
const CLICK: Action = Action::Button {
    x: -100,
    y: 0,
    button: Button::Left,
    down: true,
};
const RELEASE: Action = Action::Button {
    x: -100,
    y: 0,
    button: Button::Left,
    down: false,
};
fn track(events: &[(u64, Action)]) -> Arc<Track> {
    Arc::new(Track {
        desktop: DESKTOP,
        monitors: vec![DESKTOP],
        events: events
            .iter()
            .map(|&(delay_us, action)| Event { delay_us, action })
            .collect(),
    })
}
fn doc() -> Document {
    Document::new(
        "Example",
        Content::Macro {
            track: track(&[(0, DOWN), (50, UP)]),
        },
    )
}
fn opts() -> Options {
    Options {
        start_s: 0,
        ..Default::default()
    }
}
#[derive(Default)]
struct Log {
    events: Vec<(Action, bool)>,
    fail: Option<usize>,
}
impl Output for Log {
    fn send(&mut self, a: Action, _: Screen, cleanup: bool) -> Result<(), String> {
        if self.fail == Some(self.events.len()) {
            self.fail = None;
            return Err("Test failure".into());
        }
        self.events.push((a, cleanup));
        Ok(())
    }
}
fn run(log: &mut Log, events: &[(u64, Action)]) -> Result<(), String> {
    let d = Document::new(
        "Test",
        Content::Macro {
            track: track(events),
        },
    );
    playback::run(
        log,
        &Control::new(opts(), d.name.clone()),
        &d.blocks(),
        opts(),
    )
}

#[test]
fn negative_origins_and_inclusive_endpoints() {
    for x in 0..3840 {
        let (abs, _) = DESKTOP.absolute(x - 1920, 0);
        assert_eq!(abs * 3840 / 65536, x);
    }
    assert_eq!(DESKTOP.absolute(-1920, -100), (0, 0));
    assert_eq!(DESKTOP.absolute(1919, 1079), (65535, 65535));
    assert_eq!(DESKTOP.absolute(-9000, 9000), (0, 65535));
    assert!(DESKTOP.contains(-1, 0));
    assert!(!DESKTOP.contains(1920, 1079));
}

#[test]
fn unicode_keys_keep_distinct_units_in_recording_and_storage() {
    let mut recorder = Recorder::new(DESKTOP, vec![DESKTOP]);
    let make_key = |scan, down| Action::Key {
        vk: 0xe7,
        scan,
        down,
        extended: false,
    };
    // Both keys use VK_PACKET. Each must keep its own matching release.
    let expected = [
        make_key(0x20ac, true),
        make_key(0x4e2d, true),
        make_key(0x20ac, false),
        make_key(0x4e2d, false),
    ];
    for key in expected {
        recorder.push(key, Instant::now());
    }
    let d = Document::new(
        "UTF-16",
        Content::Macro {
            track: Arc::new(recorder.track),
        },
    );
    let d: Document = serde_json::from_slice(&serde_json::to_vec(&d).unwrap()).unwrap();
    d.validate().unwrap();
    let mut log = Log::default();
    playback::run(
        &mut log,
        &Control::new(opts(), d.name.clone()),
        &d.blocks(),
        opts(),
    )
    .unwrap();
    assert_eq!(log.events, expected.map(|key| (key, false)));
    let invalid = Action::Key {
        vk: 65,
        scan: 0x20ac,
        extended: false,
        down: true,
    };
    let bad = Document::new(
        "Bad",
        Content::Macro {
            track: track(&[(0, invalid)]),
        },
    );
    assert!(bad.validate().is_err());
}

#[test]
fn documented_json_is_a_valid_recording() {
    let json = include_str!("../docs/architecture.md")
        .split("```json")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let d: Document = serde_json::from_str(json).unwrap();
    d.validate().unwrap();
    assert_eq!(d.events(), 1);
}

#[test]
fn cycle_iterator_preserves_waits_and_counts_without_copying_events() {
    let mut blocks = doc().blocks();
    blocks.push(Block::Wait {
        duration: Delay {
            value: 5,
            unit: Unit::Minutes,
        },
    });
    blocks.push(Block::Repeat {
        name: "B".into(),
        count: MAX_REPEAT,
        track: track(&[(0, DOWN), (10, UP)]),
    });
    let cycle = Cycle::new(&blocks).unwrap();
    assert_eq!(cycle.event_count, 2_000_000);
    let mut steps = cycle.steps();
    assert!(matches!(steps.next(), Some(Step::Play("Example", _))));
    assert!(matches!(steps.next(), Some(Step::Wait(300))));
    assert!(matches!(steps.next(), Some(Step::Play("B", _))));
}
#[test]
fn large_delays_and_units() {
    for (unit, n) in [(Unit::Seconds, 1), (Unit::Minutes, 60), (Unit::Hours, 3600)] {
        assert_eq!(
            Delay {
                value: MAX_REPEAT,
                unit
            }
            .seconds(),
            u64::from(MAX_REPEAT) * n
        )
    }
}
#[test]
fn recorder_preserves_deltas_and_ignores_initial_releases() {
    let mut r = Recorder::new(DESKTOP, vec![DESKTOP]);
    let now = Instant::now();
    r.push(UP, now);
    r.push(RELEASE, now);
    r.push(DOWN, now);
    r.push(CLICK, now + Duration::from_micros(1234));
    assert!(r.dragging());
    r.push(RELEASE, now + Duration::from_micros(1240));
    assert!(!r.dragging());
    assert_eq!(r.track.events.len(), 3);
    assert_eq!(r.track.events[1].delay_us, 1234);
    assert_eq!(r.track.events[2].delay_us, 6);
}
#[test]
fn reserved_and_duplicate_shortcuts() {
    let keys = Config::default().hotkeys;
    assert!(hotkeys::validate(keys).is_ok());
    assert!(hotkeys::validate([1, 1, 3, 4]).is_err());
    assert!(hotkeys::validate([12, 2, 3, 4]).is_err());
    assert!(hotkeys::validate([0, 2, 3, 4]).is_err());
    assert_eq!(hotkeys::action(keys, 0x7b), Some(Command::Stop));
    assert_eq!(hotkeys::action(keys, 65), None);
}
#[test]
fn invalid_preferences_are_bounded() {
    let mut cfg: Config = serde_json::from_str(
        r#"{"opacity":1,"options":{"speed":0,"cycles":0},"hotkeys":[1,1,1,1]}"#,
    )
    .unwrap();
    cfg.sanitize();
    assert_eq!(cfg.opacity, 50);
    assert_eq!(cfg.options.speed, 1.);
    assert_eq!(cfg.options.cycles, 1);
    assert_eq!(cfg.hotkeys, Config::default().hotkeys);
    for n in 0..10 {
        cfg.touch(format!("{n}.bacon").into());
    }
    cfg.touch("6.bacon".into());
    assert_eq!(cfg.recent.len(), 8);
    assert_eq!(cfg.recent[0].to_str(), Some("6.bacon"));
}
#[test]
fn recording_roundtrip_and_atomic_replace() {
    let p = std::env::temp_dir().join(format!("bacon-task-{}-roundtrip.bacon", std::process::id()));
    let mut d = doc();
    storage::save(&p, &d).unwrap();
    d.name = "Zażółć".into();
    storage::save(&p, &d).unwrap();
    let data = storage::load(&p).unwrap();
    assert_eq!(data.name, "Zażółć");
    assert_eq!(data.blocks()[0].track().unwrap().events[1].action, UP);
    d.version = 99;
    assert!(storage::save(&p, &d).is_err());
    assert_eq!(storage::load(&p).unwrap().version, VERSION);
    std::fs::remove_file(p).unwrap();
}
#[test]
fn malformed_data_and_incompatible_versions_are_rejected() {
    let mut d = doc();
    d.version += 1;
    assert!(d.validate().is_err());
    assert!(serde_json::from_str::<Document>(r#"{"name":"broken"}"#).is_err());
    let mut json = serde_json::to_value(doc()).unwrap();
    json["content"]["macro"]["track"]["events"][0]["action"]["unexpected"] = true.into();
    assert!(serde_json::from_value::<Document>(json).is_err());
    for a in [
        Action::Move { x: 99999, y: 0 },
        Action::Key {
            vk: 0,
            scan: 0,
            extended: false,
            down: false,
        },
    ] {
        let d = Document::new(
            "Bad",
            Content::Macro {
                track: track(&[(0, a)]),
            },
        );
        assert!(d.validate().is_err());
    }
    let empty = Document::new(
        "Empty",
        Content::Sequence {
            blocks: vec![Block::Wait {
                duration: Delay {
                    value: 1,
                    unit: Unit::Hours,
                },
            }],
        },
    );
    assert!(empty.validate().is_err());
}
#[test]
fn nested_repeats_are_lazy_and_ordered() {
    let mut blocks = doc().blocks();
    blocks.push(Block::Repeat {
        name: "B".into(),
        count: 3,
        track: track(&[(0, CLICK), (0, RELEASE)]),
    });
    let seq = Document::new("Sequence", Content::Sequence { blocks });
    let bytes = serde_json::to_vec(&seq).unwrap();
    let d: Document = serde_json::from_slice(&bytes).unwrap();
    d.validate().unwrap();
    let o = Options {
        cycles: 2,
        ..opts()
    };
    let c = Control::new(o, d.name.clone());
    let mut log = Log::default();
    playback::run(&mut log, &c, &d.blocks(), o).unwrap();
    assert_eq!(c.snapshot().done, 2);
    assert_eq!(log.events.len(), 16);
    assert_eq!(log.events[8], (DOWN, false));
    assert_eq!(log.events[15], (RELEASE, false));
}
#[test]
fn error_releases_only_successfully_pressed_inputs_in_reverse() {
    let mut log = Log {
        fail: Some(2),
        ..Default::default()
    };
    assert!(run(&mut log, &[(0, DOWN), (0, CLICK), (0, UP)]).is_err());
    assert_eq!(
        log.events,
        vec![(DOWN, false), (CLICK, false), (RELEASE, true), (UP, true)]
    );
}
#[test]
fn held_key_autorepeat_has_one_cleanup_and_orphans_are_skipped() {
    let mut log = Log::default();
    run(&mut log, &[(0, UP), (0, DOWN), (0, DOWN)]).unwrap();
    assert_eq!(log.events, vec![(DOWN, false), (DOWN, false), (UP, true)]);
}
#[test]
fn cleanup_retries_after_a_transient_error() {
    let mut log = Log {
        fail: Some(1),
        ..Default::default()
    };
    assert!(run(&mut log, &[(0, DOWN)]).is_err());
    assert_eq!(log.events, vec![(DOWN, false), (UP, true)]);
}
fn until(mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(3));
        thread::sleep(Duration::from_millis(1))
    }
}
#[test]
fn emergency_stop_interrupts_a_paused_multi_hour_gap() {
    let o = Options {
        forever: true,
        gap: Delay {
            value: 48,
            unit: Unit::Hours,
        },
        ..opts()
    };
    let c = Arc::new(Control::new(o, "test".into()));
    let ctrl = c.clone();
    let (tx, rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        playback::run(&mut Log::default(), &ctrl, &doc().blocks(), o).unwrap();
        tx.send(()).unwrap();
    });
    until(|| c.snapshot().state == State::Waiting);
    c.toggle();
    let before = c.snapshot();
    thread::sleep(Duration::from_millis(25));
    assert_eq!(c.snapshot().left, before.left);
    assert_eq!(before.done, 1);
    assert_eq!(before.state, State::Paused);
    c.stop();
    rx.recv_timeout(Duration::from_secs(1)).unwrap();
    worker.join().unwrap();
}
#[test]
fn pause_preserves_event_cursor_and_remaining_delay() {
    let c = Arc::new(Control::new(opts(), "test".into()));
    let ctrl = c.clone();
    let worker = thread::spawn(move || {
        let mut log = Log::default();
        let d = Document::new(
            "Test",
            Content::Macro {
                track: track(&[(0, CLICK), (180000, RELEASE)]),
            },
        );
        playback::run(&mut log, &ctrl, &d.blocks(), opts()).unwrap();
        log.events
    });
    until(|| c.snapshot().fraction == 0.5);
    c.toggle();
    let elapsed = c.snapshot().elapsed;
    thread::sleep(Duration::from_millis(70));
    assert_eq!(elapsed, c.snapshot().elapsed);
    c.toggle();
    assert_eq!(
        worker.join().unwrap(),
        vec![(CLICK, false), (RELEASE, false)]
    );
    assert!(c.snapshot().elapsed >= Duration::from_millis(180));
}
#[test]
fn stop_mid_track_releases_a_held_key() {
    let c = Arc::new(Control::new(opts(), "test".into()));
    let ctrl = c.clone();
    let worker = thread::spawn(move || {
        let mut log = Log::default();
        let d = Document::new(
            "Test",
            Content::Macro {
                track: track(&[(0, DOWN), (86_400_000_000, UP)]),
            },
        );
        playback::run(&mut log, &ctrl, &d.blocks(), opts()).unwrap();
        log.events
    });
    until(|| c.snapshot().fraction > 0.);
    c.stop();
    assert_eq!(worker.join().unwrap(), vec![(DOWN, false), (UP, true)]);
}
#[test]
fn cancellation_during_start_delay_sends_nothing() {
    let o = Options {
        start_s: 86400,
        ..opts()
    };
    let c = Arc::new(Control::new(o, "test".into()));
    let ctrl = c.clone();
    let worker = thread::spawn(move || {
        let mut log = Log::default();
        playback::run(&mut log, &ctrl, &doc().blocks(), o).unwrap();
        log.events
    });
    until(|| c.snapshot().state == State::Waiting);
    c.stop();
    assert!(worker.join().unwrap().is_empty());
}

#[test]
fn full_screen_ocr_version_compatibility() {
    let mut sequence = Document::new(
        "Full screen",
        Content::Sequence {
            blocks: vec![
                Block::Play {
                    name: "Macro".into(),
                    track: track(&[(0, DOWN), (50, UP)]),
                },
                Block::WaitImage {
                    pattern: Some(crate::vision::Pattern {
                        rect: Screen {
                            x: 0,
                            y: 0,
                            width: 1920,
                            height: 1080,
                        },
                        rgb: vec![],
                        text: Some("VICTORY".into()),
                        full_screen: true,
                    }),
                    timeout: Delay {
                        value: 15,
                        unit: Unit::Minutes,
                    },
                    watchers: vec![],
                },
            ],
        },
    );
    assert!(sequence.validate().is_ok());
    let json = serde_json::to_string(&sequence).unwrap();
    let loaded: Document = serde_json::from_str(&json).unwrap();
    assert!(loaded.validate().is_ok());
    sequence.version = 3;
    assert!(sequence.validate().is_err());

    // Version 3 still supports saved regional text rules.
    if let Content::Sequence { blocks } = &mut sequence.content
        && let Block::WaitImage {
            pattern: Some(p), ..
        } = &mut blocks[1]
    {
        p.rect.width = crate::vision::TEXT_WIDTH;
        p.rect.height = crate::vision::TEXT_HEIGHT;
        p.full_screen = false;
    }
    assert!(sequence.validate().is_ok());
    let json = serde_json::to_string(&sequence).unwrap();
    assert!(!json.contains("full_screen"));
    let loaded: Document = serde_json::from_str(&json).unwrap();
    assert!(loaded.validate().is_ok());
}
