use super::{paint::*, *};
use crate::{
    config::SPEEDS,
    sequence::{Delay, MAX_REPEAT, Unit},
};
use egui::{
    Align, Align2, Color32, ComboBox, DragValue, FontId, Layout, Rect, RichText, Stroke, Ui,
    UiBuilder, vec2,
};

impl App {
    pub(super) fn main_page(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let w = r.width();
        let c = ui.ctx().clone();
        let idle = self.idle();
        let ready = self.doc.as_ref().is_some_and(Document::ready);
        logo(ui, r.min + vec2(4., 6.));
        label(ui, r.min + vec2(50., 13.), "Bacon Task", 22., INK);
        label(
            ui,
            r.min + vec2(51., 35.),
            "Record. Replay. Repeat.",
            12.,
            DIM,
        );
        let at = |i: f32| area(r, w - i * 38. + 4., 5., 34., 34.);
        if tool(ui, at(5.2), Icon::Open, EN.open, idle, false) {
            self.ask(Pending::Open(None), &c)
        }
        if tool(ui, at(4.2), Icon::Save, EN.save, idle && ready, self.dirty) {
            self.save()
        }
        ui.painter().vline(
            r.right() - 113.,
            r.top() + 12. ..=r.top() + 32.,
            Stroke::new(1., RULE),
        );
        if tool(ui, at(3.), Icon::Pin, EN.pin, true, self.cfg.pinned) {
            self.cfg.pinned = !self.cfg.pinned
        }
        if tool(ui, at(2.), Icon::Shrink, EN.compact, true, false) {
            self.toggle_compact(&c)
        }
        if tool(ui, at(1.), Icon::Settings, EN.settings, idle, false) {
            self.page = Page::Settings;
            self.draft_keys = self.cfg.hotkeys;
        }
        let p = self.progress();
        self.status(ui, area(r, 0., 58., w, 106.), &p);
        let bw = (w - 24.) / 4.;
        for (i, (cmd, kind, enabled)) in [
            (
                Command::Record,
                Icon::Record,
                idle || p.state == State::Recording,
            ),
            (Command::Play, Icon::Play, idle && ready),
            (
                Command::Pause,
                if p.state == State::Paused {
                    Icon::Play
                } else {
                    Icon::Pause
                },
                matches!(self.session, Session::Playback(_)),
            ),
            (Command::Stop, Icon::Stop, p.state != State::Idle),
        ]
        .into_iter()
        .enumerate()
        {
            let b = area(r, i as f32 * (bw + 8.), 176., bw, 56.);
            let res = hit(ui, b, ("transport", i), enabled);
            let focus = enabled && (res.hovered() || res.has_focus());
            let primary = enabled && (i == 0 || i == 3);
            let fill = if primary {
                if focus { PEACH } else { CORAL }
            } else if focus {
                FIELD
            } else {
                PANEL
            };
            let text = if primary {
                BG
            } else if enabled {
                INK
            } else {
                Color32::from_gray(135)
            };
            ui.painter().rect_filled(b, 10, fill);
            let title = if i == 2 && p.state == State::Paused {
                EN.controls[4]
            } else if i == 0 && p.state == State::Recording {
                "Finish"
            } else {
                EN.controls[i]
            };
            icon(
                ui,
                b.center() + vec2(-27., -8.),
                kind,
                if i == 1 && enabled { MINT } else { text },
            );
            center(ui, b.center() + vec2(10., -8.), title, 15., text);
            center(
                ui,
                b.center() + vec2(0., 11.),
                format!("F{}", self.cfg.hotkeys[cmd as usize]),
                11.5,
                if primary {
                    Color32::from_rgb(89, 40, 33)
                } else {
                    DIM
                },
            );
            if enabled && res.clicked() {
                self.command(cmd, &c)
            }
        }
        let h = (r.height() - 316.).clamp(106., 160.);
        let options = area(r, 0., 245., w, h);
        self.options(ui, options, idle);
        let y = options.bottom() - r.top() + 12.;
        let flow = area(r, 0., y, 161., 32.);
        let res = hit(ui, flow, "editor", idle);
        ui.painter()
            .rect_filled(flow, 7, if res.hovered() { FIELD } else { PANEL });
        icon(ui, flow.left_center() + vec2(18., 0.), Icon::Flow, PEACH);
        label(
            ui,
            flow.left_center() + vec2(36., 0.),
            EN.sequence,
            14.,
            if idle { INK } else { DIM },
        );
        if idle && res.clicked() {
            match &self.doc {
                Some(Document {
                    content: Content::Sequence { .. },
                    ..
                }) => self.page = Page::Editor,
                Some(doc) => {
                    self.doc = Some(Document::new(
                        "New sequence",
                        Content::Sequence {
                            blocks: doc.blocks(),
                        },
                    ));
                    self.dirty = true;
                    self.last = Progress::default();
                    self.page = Page::Editor;
                }
                None => self.execute(Pending::New, &c),
            }
        }
        let mut footer = ui.new_child(
            UiBuilder::new()
                .max_rect(area(r, 170., y, w - 170., 32.))
                .layout(Layout::right_to_left(Align::Center)),
        );
        footer.add_enabled_ui(idle, |ui| {
            ui.menu_button("Recent", |ui| {
                if self.cfg.recent.is_empty() {
                    ui.weak("No recent files");
                }
                for path in self.cfg.recent.clone() {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    if ui
                        .button(name.as_ref())
                        .on_hover_text(path.display().to_string())
                        .clicked()
                    {
                        ui.close();
                        self.ask(Pending::Open(Some(path)), &c)
                    }
                }
                if !self.cfg.recent.is_empty() {
                    ui.separator();
                    if ui.button("Clear history").clicked() {
                        self.cfg.recent.clear();
                        ui.close();
                    }
                }
            });
            if self.doc.is_some()
                && ui
                    .button("New")
                    .on_hover_text("Start a new sequence")
                    .clicked()
            {
                self.ask(Pending::New, &c)
            }
        });
    }
    fn status(&mut self, ui: &mut Ui, r: Rect, p: &Progress) {
        card(ui, r);
        let color = state_color(p.state);
        let w = r.width();
        ui.painter()
            .circle_filled(r.min + vec2(21., 20.), 4., color);
        label(ui, r.min + vec2(33., 20.), EN.status(p.state), 13., color);
        let count = self.count();
        let desc = if self.dirty && p.state == State::Idle {
            format!("{count} events   •   Unsaved")
        } else {
            format!("{count} events")
        };
        ui.painter().text(
            r.right_top() + vec2(-16., 20.),
            Align2::RIGHT_CENTER,
            desc,
            FontId::proportional(12.),
            if self.dirty { PEACH } else { DIM },
        );
        let place = area(r, 15., 31., w - 172., 29.);
        if p.state == State::Idle
            && let Some(d) = &mut self.doc
        {
            let edit = egui::TextEdit::singleline(&mut d.name)
                .id_salt("doc-name")
                .font(FontId::proportional(19.))
                .char_limit(64)
                .text_color(INK)
                .hint_text("Name this macro")
                .frame(egui::Frame::NONE);
            if ui.place(place, edit).on_hover_text("Edit name").changed() {
                self.dirty = true
            }
        } else {
            let name = if p.name.is_empty() {
                "No macro loaded"
            } else {
                &p.name
            };
            ui.painter().with_clip_rect(place).text(
                place.left_center(),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(19.),
                INK,
            );
        }
        ui.painter().text(
            r.right_top() + vec2(-16., 46.),
            Align2::RIGHT_CENTER,
            time(p.elapsed),
            FontId::monospace(20.),
            INK,
        );
        let bar = area(r, 16., 66., w - 32., 4.);
        ui.painter().rect_filled(bar, 2, RULE);
        let fraction = match p.total {
            Some(n) => (p.done as f32 + p.fraction) / n as f32,
            None => p.fraction,
        }
        .clamp(0., 1.);
        if fraction > 0. {
            ui.painter().rect_filled(
                area(bar, 0., 0., bar.width() * fraction, 4.),
                2,
                if p.state == State::Idle { CORAL } else { color },
            );
        }
        let cycles = if p.state == State::Recording {
            "Capturing input".into()
        } else {
            format!("Cycles    {} / {}", p.done, goal(p))
        };
        label(ui, r.min + vec2(16., 87.), cycles, 13., DIM);
        let next = if p.left.is_zero() {
            "Next    —".into()
        } else {
            format!("Next    {}", countdown(p))
        };
        ui.painter().text(
            r.right_top() + vec2(-16., 87.),
            Align2::RIGHT_CENTER,
            next,
            FontId::proportional(13.),
            DIM,
        );
    }
    fn options(&mut self, ui: &mut Ui, r: Rect, enabled: bool) {
        card(ui, r);
        let w = r.width();
        let h = r.height();
        let o = &mut self.cfg.options;
        let mut content = ui.new_child(UiBuilder::new().max_rect(r).id_salt("playback-options"));
        let ui = &mut content;
        if !enabled {
            ui.disable()
        }
        let y = h * 0.25;
        label(ui, r.min + vec2(15., y), "Cycles", 13., DIM);
        if !o.forever {
            ui.place(
                area(r, 63., y - 14., 62., 28.),
                DragValue::new(&mut o.cycles).range(1..=MAX_REPEAT),
            );
        } else {
            center(ui, r.min + vec2(94., y), "∞", 23., PEACH)
        }
        ui.place(
            area(r, 131., y - 14., 87., 28.),
            egui::Checkbox::new(&mut o.forever, "Infinite"),
        );
        label(ui, r.min + vec2(w - 222., y), "Interval", 13., DIM);
        let mut gap = ui.new_child(
            UiBuilder::new()
                .max_rect(area(r, w - 156., y - 14., 145., 28.))
                .layout(Layout::left_to_right(Align::Center)),
        );
        delay(&mut gap, &mut o.gap, 0);
        ui.painter().hline(
            r.left() + 15. ..=r.right() - 15.,
            r.center().y,
            Stroke::new(1., RULE),
        );
        let y = h * 0.75;
        label(ui, r.min + vec2(15., y), "Speed", 13., DIM);
        let bw = ((w - 222.) / 6.).min(58.);
        for (i, speed) in SPEEDS.into_iter().enumerate() {
            let b = area(r, 62. + i as f32 * bw, y - 14., bw - 2., 28.);
            let button = hit(ui, b, ("speed", i), enabled);
            let on = o.speed == speed;
            ui.painter().rect_filled(
                b,
                5,
                if on {
                    PEACH
                } else if button.hovered() {
                    RULE
                } else {
                    FIELD
                },
            );
            center(
                ui,
                b.center(),
                format!("{speed}×"),
                12.,
                if on { BG } else { INK },
            );
            if enabled && button.clicked() {
                o.speed = speed;
            }
        }
        label(ui, r.min + vec2(w - 146., y), "Start delay", 13., DIM);
        ui.place(
            area(r, w - 78., y - 14., 63., 28.),
            DragValue::new(&mut o.start_s).suffix(" s").range(0..=86400),
        );
    }
    pub(super) fn compact(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let p = self.progress();
        let color = state_color(p.state);
        let c = ui.ctx().clone();
        let w = r.width();
        ui.painter()
            .circle_filled(r.left_center() + vec2(6., 0.), 4., color);
        label(
            ui,
            r.left_center() + vec2(17., 0.),
            EN.status(p.state),
            13.,
            color,
        );
        let cycles = format!("{} / {}", p.done, goal(&p));
        let clip = area(r, 88., 0., w - 272., 42.);
        ui.painter().with_clip_rect(clip).text(
            clip.center(),
            Align2::CENTER_CENTER,
            cycles,
            FontId::proportional(12.),
            INK,
        );
        center(
            ui,
            r.right_center() - vec2(144., 0.),
            if p.left.is_zero() {
                "—".into()
            } else {
                countdown(&p)
            },
            13.,
            PEACH,
        );
        let pause = if p.state == State::Paused {
            Icon::Play
        } else {
            Icon::Pause
        };
        if tool(
            ui,
            area(r, w - 102., 4., 32., 34.),
            pause,
            "Pause / Resume",
            matches!(self.session, Session::Playback(_)),
            false,
        ) {
            self.command(Command::Pause, &c)
        }
        if tool(
            ui,
            area(r, w - 67., 4., 32., 34.),
            Icon::Stop,
            "Stop",
            p.state != State::Idle,
            p.state != State::Idle,
        ) {
            self.stop()
        }
        if tool(
            ui,
            area(r, w - 32., 4., 32., 34.),
            Icon::Expand,
            "Full window",
            true,
            false,
        ) {
            self.toggle_compact(&c)
        }
    }
    fn heading(&mut self, ui: &mut Ui, title: &str) {
        let r = ui.max_rect();
        if tool(
            ui,
            area(r, 0., 1., 32., 32.),
            Icon::Back,
            "Back",
            !self.binding,
            false,
        ) {
            self.page = Page::Main
        }
        label(ui, r.min + vec2(43., 16.), title, 21., INK);
        if ui
            .place(
                area(r, r.width() - 70., 1., 70., 32.),
                egui::Button::new("Done"),
            )
            .clicked()
            && !self.binding
        {
            self.page = Page::Main
        }
        ui.add_space(46.);
    }
    pub(super) fn settings(&mut self, ui: &mut Ui) {
        self.heading(ui, EN.settings);
        egui::ScrollArea::vertical()
            .max_height(ui.max_rect().height() - 80.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("WINDOW").size(12.).color(PEACH));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.cfg.pinned, "Always on top");
                    ui.add_space(16.);
                    ui.label("Opacity");
                    ui.add(egui::Slider::new(&mut self.cfg.opacity, 50..=100).suffix("%"));
                });
                ui.checkbox(&mut self.cfg.tray, "Minimize to the system tray");
                ui.checkbox(
                    &mut self.cfg.hide_on_play,
                    "Hide during playback to keep click targets clear",
                );
                ui.separator();
                ui.label(RichText::new("GLOBAL SHORTCUTS").size(12.).color(PEACH));
                ui.add_enabled_ui(!self.binding, |ui| {
                    ui.horizontal(|ui| {
                        for (i, key) in self.draft_keys.iter_mut().enumerate() {
                            ui.vertical(|ui| {
                                ui.set_width(105.);
                                ui.label(["Record", "Play", "Pause / Resume", "Emergency stop"][i]);
                                ComboBox::from_id_salt(("keys", i))
                                    .width(90.)
                                    .selected_text(format!("F{key}"))
                                    .show_ui(ui, |ui| {
                                        for k in 1..=24 {
                                            if k != 12 || i == 3 {
                                                ui.selectable_value(key, k, format!("F{k}"));
                                            }
                                        }
                                    });
                            });
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Reset").clicked() {
                            self.draft_keys = Config::default().hotkeys;
                        }
                        if ui.button("Apply shortcuts").clicked() {
                            match hotkeys::validate(self.draft_keys) {
                                Err(e) => self.error = Some(e),
                                Ok(()) => {
                                    self.binding = true;
                                    self.service.send(Request::Bind(self.draft_keys));
                                }
                            }
                        }
                        if self.cfg.hotkeys != self.draft_keys {
                            ui.colored_label(PEACH, "Changes pending");
                        }
                    });
                });
                #[cfg(target_os = "linux")]
                {
                    if self.shared_shortcuts {
                        ui.colored_label(PEACH, "X11 shared shortcuts active");
                        ui.weak(
                            "The desktop or game may also receive these keys. Test F12 before playback.",
                        );
                    } else {
                        ui.weak("X11 • F12 requests emergency stop. Only open trusted files.");
                    }
                }
                #[cfg(windows)]
                ui.weak("F12 is reserved by Windows. Emergency stop is active during a session.");
                #[cfg(windows)]
                ui.weak("Only open trusted files. Windows can block input to elevated apps.");
            });
    }
    pub(super) fn editor(&mut self, ui: &mut Ui) {
        self.heading(ui, EN.sequence);
        let mut job = None;
        let mut capture = None;
        let mut save = false;
        let mut new = false;
        let Some(Document {
            name,
            version,
            content: Content::Sequence { blocks },
            ..
        }) = &mut self.doc
        else {
            self.page = Page::Main;
            return;
        };
        ui.horizontal(|ui| {
            ui.label("Name");
            if ui
                .add(
                    egui::TextEdit::singleline(name)
                        .char_limit(64)
                        .desired_width(ui.available_width() - 157.),
                )
                .changed()
            {
                self.dirty = true
            }
            if ui.button("New").clicked() {
                new = true
            }
            if ui.button("Save as…").clicked() {
                save = true
            }
        });
        ui.horizontal(|ui| {
            ui.add_enabled_ui(blocks.len() < MAX_BLOCKS, |ui| {
                if ui.button("+ Play macro").clicked() {
                    job = Some(Target::Insert(false))
                }
                if ui.button("+ Wait").clicked() {
                    blocks.push(Block::Wait {
                        duration: Delay {
                            value: 30,
                            unit: Unit::Seconds,
                        },
                    });
                    self.dirty = true;
                }
                if ui.button("+ Repeat macro").clicked() {
                    job = Some(Target::Insert(true))
                }
            });
        });
        ui.add_enabled_ui(blocks.len() < MAX_BLOCKS, |ui| {
            if ui.button("+ Visual wait").clicked() {
                *version = crate::sequence::VERSION;
                blocks.push(Block::WaitImage {
                    pattern: None,
                    timeout: Delay {
                        value: 10,
                        unit: Unit::Minutes,
                    },
                    watchers: vec![],
                });
                self.dirty = true;
            }
        });
        ui.weak(
            "Blocks run in order. Capture an image, OCR region or entire monitor after 4 seconds.",
        );
        let mut movement = None;
        let len = blocks.len();
        egui::ScrollArea::vertical()
            .max_height(ui.max_rect().height() - 220.)
            .show(ui, |ui| {
                if blocks.is_empty() {
                    ui.add_space(34.);
                    ui.centered_and_justified(|ui| ui.weak("Add a saved macro to start."));
                }
                for (i, block) in blocks.iter_mut().enumerate() {
                    ui.push_id(i, |ui| {
                        egui::Frame::NONE
                            .inner_margin(8)
                            .fill(PANEL)
                            .corner_radius(8)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.colored_label(PEACH, format!("{:02}", i + 1));
                                    match block {
                                        Block::Wait { duration } => {
                                            ui.label("Wait");
                                            let before = *duration;
                                            delay(ui, duration, 1);
                                            self.dirty |= before != *duration;
                                        }
                                        Block::WaitImage { .. } => {
                                            ui.label("Visual wait");
                                        }
                                        Block::Play { name, .. } | Block::Repeat { name, .. } => {
                                            ui.add_sized(
                                                [137., 27.],
                                                egui::Label::new(name.as_str()).truncate(),
                                            )
                                            .on_hover_text(name.as_str());
                                            if ui
                                                .button("Change")
                                                .on_hover_text("Choose another macro")
                                                .clicked()
                                            {
                                                job = Some(Target::Replace(i))
                                            }
                                            if let Block::Repeat { count, .. } = block {
                                                self.dirty |= ui
                                                    .add_sized(
                                                        [57., 27.],
                                                        DragValue::new(count)
                                                            .range(1..=MAX_REPEAT)
                                                            .suffix("×"),
                                                    )
                                                    .changed();
                                            }
                                        }
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.button("×").on_hover_text("Remove").clicked() {
                                            movement = Some((i, None))
                                        }
                                        if ui
                                            .add_enabled(i + 1 < len, egui::Button::new("↓"))
                                            .on_hover_text("Move down")
                                            .clicked()
                                        {
                                            movement = Some((i, Some(i + 1)))
                                        }
                                        if ui
                                            .add_enabled(i > 0, egui::Button::new("↑"))
                                            .on_hover_text("Move up")
                                            .clicked()
                                        {
                                            movement = Some((i, Some(i - 1)))
                                        }
                                    });
                                });
                                if let Block::WaitImage {
                                    pattern,
                                    timeout,
                                    watchers,
                                } = block
                                {
                                    ui.horizontal(|ui| {
                                        ui.label("Timeout");
                                        let before = *timeout;
                                        delay(ui, timeout, 1);
                                        self.dirty |= before != *timeout;
                                    });
                                    let (mode, changed) = visual_condition(ui, pattern);
                                    if let Some(text) = mode {
                                        capture = Some((i, None, text));
                                    }
                                    self.dirty |= changed;
                                    let mut remove = None;
                                    for (j, w) in watchers.iter_mut().enumerate() {
                                        ui.push_id(j, |ui| {
                                            ui.separator();
                                            ui.horizontal(|ui| {
                                                ui.label(format!("Watcher {}", j + 1));
                                                if ui
                                                    .button(if w.recovery.is_some() {
                                                        "Change macro"
                                                    } else {
                                                        "Choose macro"
                                                    })
                                                    .clicked()
                                                {
                                                    job = Some(Target::Recovery(i, j));
                                                }
                                                if ui.button("×").clicked() {
                                                    remove = Some(j);
                                                }
                                            });
                                            let (mode, changed) =
                                                visual_condition(ui, &mut w.pattern);
                                            if let Some(text) = mode {
                                                capture = Some((i, Some(j), text));
                                            }
                                            self.dirty |= changed;
                                        });
                                    }
                                    if let Some(j) = remove {
                                        watchers.remove(j);
                                        self.dirty = true;
                                    }
                                    if ui
                                        .add_enabled(
                                            watchers.len() < 4,
                                            egui::Button::new("+ Watcher"),
                                        )
                                        .clicked()
                                    {
                                        watchers.push(crate::sequence::Watcher::default());
                                        self.dirty = true;
                                    }
                                }
                            });
                    });
                }
            });
        if let Some((i, dest)) = movement {
            if let Some(j) = dest {
                blocks.swap(i, j)
            } else {
                blocks.remove(i);
            }
            self.dirty = true;
        }
        if let Some((block, watcher, text)) = capture {
            self.file(Job::Capture(block, watcher, text));
        } else if let Some(target) = job {
            self.file(Job::Open(None, target))
        }
        if new {
            self.ask(Pending::New, ui.ctx())
        }
        if save {
            if self.doc.as_ref().is_some_and(Document::ready) {
                self.save()
            } else {
                self.error = Some("Enter a name and add at least one macro.".into())
            }
        }
    }
    pub(super) fn message(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let error = self.error.as_deref();
        let msg = if self.busy {
            "Working with file…"
        } else {
            error.unwrap_or(EN.privacy)
        };
        let line = area(r, 0., r.height() - 19., r.width(), 19.);
        let res = ui.place(
            line,
            egui::Label::new(RichText::new(msg).size(12.).color(if error.is_some() {
                PEACH
            } else {
                DIM
            }))
            .truncate()
            .sense(egui::Sense::click()),
        );
        if error.is_some()
            && res
                .on_hover_text(format!("{msg}\nClick to dismiss"))
                .clicked()
        {
            self.error = None
        }
    }
    pub(super) fn confirm(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending.clone() else {
            return;
        };
        if !self.idle() {
            return;
        }
        if matches!(pending, Pending::Close) && !self.dirty {
            self.pending = None;
            self.execute(pending, ctx);
            return;
        }
        let layout = matches!(pending, Pending::Layout);
        let reply=egui::Modal::new(egui::Id::unique("confirm")).show(ctx,|ui|{
            ui.set_width(330.);
            ui.heading(if layout{"Display layout changed"}else{"Discard unsaved changes?"});
            ui.label(if layout{"Pointer coordinates will scale to your current desktop. Check that the intended targets are in place."}else{"Save your work first if you want to keep it."});
            ui.horizontal(|ui|{
                if ui.button("Cancel").clicked(){self.pending=None}
                if ui.button(if layout{"Play anyway"}else{"Discard"}).clicked(){self.pending=None;self.execute(pending,ctx)}
            });
        });
        if reply.should_close() {
            self.pending = None
        }
    }
}
/// Return the requested capture mode and whether the text was edited.
fn visual_condition(
    ui: &mut Ui,
    pattern: &mut Option<crate::vision::Pattern>,
) -> (Option<CaptureMode>, bool) {
    let mut capture = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(match pattern.as_ref() {
            Some(p) if p.full_screen => "Full screen OCR set",
            Some(p) if p.text.is_some() => "OCR area set",
            Some(_) => "Image captured",
            None => "No condition",
        });
        if ui.button("Image • 4s").clicked() {
            capture = Some(CaptureMode::Image);
        }
        if ui.button("Text • 4s").clicked() {
            capture = Some(CaptureMode::Text);
        }
        if ui.button("Full screen OCR • 4s").clicked() {
            capture = Some(CaptureMode::FullScreen);
        }
    });
    let mut changed = false;
    let full_screen = pattern.as_ref().is_some_and(|p| p.full_screen);
    if let Some(text) = pattern.as_mut().and_then(|p| p.text.as_mut()) {
        changed = ui
            .add(
                egui::TextEdit::singleline(text)
                    .hint_text("Expected text, e.g. LEVEL UP")
                    .char_limit(128),
            )
            .changed();
        if full_screen {
            ui.weak("OCR: entire monitor under the cursor. Scans about every 3 seconds. Requires Tesseract (English).");
        } else {
            ui.weak("OCR: 640 × 160 px centered on the cursor. Requires Tesseract (English).");
        }
    } else {
        ui.weak("Image: 96 × 64 px centered on the cursor.");
    }
    (capture, changed)
}
fn goal(p: &Progress) -> String {
    p.total.map_or_else(|| "∞".into(), |n| n.to_string())
}
fn countdown(p: &Progress) -> String {
    time(Duration::from_secs(p.left.as_secs_f64().ceil() as u64))
}
