use super::*;
use crate::{
    playback::State,
    sequence::{Event, Screen},
};
use std::time::Duration;

#[test]
fn horizontal_and_vertical_wheels_keep_the_signed_high_word() {
    let k = MSLLHOOKSTRUCT {
        pt: POINT { x: -130, y: 234 },
        mouseData: 0xff88_0000,
        ..Default::default()
    };
    for (msg, horizontal) in [(WM_MOUSEWHEEL, false), (WM_MOUSEHWHEEL, true)] {
        assert_eq!(
            mouse_action(msg, &k),
            Some(Action::Wheel {
                x: -130,
                y: 234,
                horizontal,
                delta: -120
            })
        );
    }
}

#[test]
fn shortcut_filter_debounces_pause_and_emergency_stop_is_direct() {
    let o = Options::default();
    let control = Arc::new(Control::new(o, "test".into()));
    let mut s = Active {
        keys: [8, 9, 10, 12],
        pressed: [false; 4],
        window: Window::default(),
        tray: RECT::default(),
        recording: None,
        playing: Some(control.clone()),
        closing: false,
    };
    assert!(!s.shortcut(65, true));
    assert!(s.shortcut(0x79, true));
    assert!(s.shortcut(0x79, true));
    assert_eq!(control.snapshot().state, State::Paused);
    assert!(s.shortcut(0x7b, true));
    // A real worker already stopped before its first event may not inject anything.
    let mut log = Silent;
    playback::run(&mut log, &control, &blocks(), o).unwrap();
    assert_eq!(control.snapshot().done, 0);
}

#[test]
fn keyboard_distinguishes_software_controls_from_our_replay() {
    let o = Options::default();
    let c = Arc::new(Control::new(o, "test".into()));
    let mut s = Active {
        keys: [8, 9, 10, 12],
        pressed: [false; 4],
        window: Window::default(),
        tray: RECT::default(),
        recording: None,
        playing: Some(c.clone()),
        closing: false,
    };
    let mut k = KBDLLHOOKSTRUCT {
        vkCode: hotkeys::virtual_key(10),
        flags: LLKHF_INJECTED,
        dwExtraInfo: TAG,
        ..Default::default()
    };
    assert!(!s.key_event(&k));
    assert_eq!(c.snapshot().state, State::Playing);
    k.dwExtraInfo = 0;
    assert!(s.key_event(&k));
    assert_eq!(c.snapshot().state, State::Paused);
    k.vkCode = hotkeys::virtual_key(12);
    assert!(s.key_event(&k));
    assert!(s.recording.is_none());
    // Let a regression fail promptly rather than hanging on a paused clock.
    c.toggle();
    let options = Options { start_s: 0, ..o };
    playback::run(&mut Silent, &c, &blocks(), options).unwrap();
    assert_eq!(c.snapshot().done, 0);
}

#[test]
fn recording_keeps_external_keys_and_excludes_controls_and_playback() {
    let desktop = Screen {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    let count = Arc::new(AtomicUsize::new(0));
    let mut active = Active {
        keys: [8, 9, 10, 12],
        pressed: [false; 4],
        window: Window(HWND_MESSAGE as isize),
        tray: RECT::default(),
        recording: Some((Recorder::new(desktop, vec![desktop]), count.clone())),
        playing: None,
        closing: false,
    };
    for (vk, tag) in [(0x42, TAG), (0x42, 0), (hotkeys::virtual_key(10), 0)] {
        for edge in [0, LLKHF_UP] {
            let key = KBDLLHOOKSTRUCT {
                vkCode: vk,
                flags: LLKHF_INJECTED | edge,
                dwExtraInfo: tag,
                ..Default::default()
            };
            assert_eq!(active.key_event(&key), vk == hotkeys::virtual_key(10));
        }
    }
    assert_eq!(count.load(Ordering::Relaxed), 2);
    let (r, _) = active.recording.unwrap();
    assert!(matches!(
        r.track.events[0].action,
        Action::Key {
            vk: 66,
            down: true,
            ..
        }
    ));
    assert!(matches!(
        r.track.events[1].action,
        Action::Key {
            vk: 66,
            down: false,
            ..
        }
    ));
}

#[test]
fn mouse_ignores_only_our_replay_tag() {
    let mut m = MSLLHOOKSTRUCT {
        pt: POINT { x: -320, y: 60 },
        flags: LLMHF_INJECTED,
        dwExtraInfo: TAG,
        ..Default::default()
    };
    assert_eq!(mouse_action(WM_LBUTTONDOWN, &m), None);
    m.dwExtraInfo = 0;
    assert_eq!(
        mouse_action(WM_LBUTTONDOWN, &m),
        Some(Action::Button {
            x: -320,
            y: 60,
            button: Button::Left,
            down: true
        })
    );
    m.flags = 0;
    assert_eq!(
        mouse_action(WM_LBUTTONUP, &m),
        Some(Action::Button {
            x: -320,
            y: 60,
            button: Button::Left,
            down: false
        })
    );
}
struct Silent;
impl playback::Output for Silent {
    fn send(&mut self, _: Action, _: Screen, _: bool) -> Result<(), String> {
        panic!("unexpected injection")
    }
}

fn blocks() -> Vec<Block> {
    let desktop = Screen {
        x: 0,
        y: 0,
        width: 1,
        height: 1,
    };
    vec![Block::Play {
        name: "Test".into(),
        track: Arc::new(Track {
            desktop,
            monitors: vec![desktop],
            events: vec![Event {
                delay_us: 0,
                action: Action::Key {
                    vk: 0x87,
                    scan: 0,
                    extended: false,
                    down: false,
                },
            }],
        }),
    }]
}

#[test]
#[ignore = "Uses a real interactive Windows message queue and temporary playback hotkeys"]
fn native_service_starts_stops_and_returns_to_idle() {
    let service = Service::start(
        Window::default(),
        [21, 22, 23, 12],
        false,
        eframe::egui::Context::default(),
    )
    .unwrap();
    // SAFETY: Only the test thread owns this additional registration. If another
    // app already owns F20, that also exercises the conflict handling path.
    let registered =
        unsafe { RegisterHotKey(null_mut(), 99, MOD_NOREPEAT, hotkeys::virtual_key(20)) != 0 };
    service.send(Request::Bind([20, 22, 23, 12]));
    let bound = loop {
        if let Notice::Bound(result) = service.rx.recv_timeout(Duration::from_secs(3)).unwrap() {
            break result;
        }
    };
    if registered {
        // SAFETY: Release the test registration on the same thread.
        unsafe {
            UnregisterHotKey(null_mut(), 99);
        }
    }
    assert!(bound.unwrap_err().contains("F20"));
    for _ in 0..2 {
        let o = Options {
            start_s: 3600,
            ..Default::default()
        };
        let c = Arc::new(Control::new(o, "test".into()));
        service.send(Request::Play(blocks(), o, c.clone(), false));
        let deadline = Instant::now() + Duration::from_secs(5);
        while c.snapshot().state != State::Waiting {
            assert!(Instant::now() < deadline, "Playback did not start");
            thread::sleep(Duration::from_millis(5));
        }
        c.toggle();
        assert_eq!(c.snapshot().state, State::Paused);
        service.send(Request::Stop);
        loop {
            match service.rx.recv_timeout(Duration::from_secs(3)).unwrap() {
                Notice::Finished(result) => {
                    result.unwrap();
                    break;
                }
                Notice::Error(msg) => eprintln!("{msg}"),
                _ => {}
            }
        }
        assert_eq!(c.snapshot().done, 0);
    }
}
