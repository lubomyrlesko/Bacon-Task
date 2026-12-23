mod files;
mod pages;
mod paint;
mod strings;
use crate::{
    config::Config,
    hotkeys::{self, Command},
    native::{
        self, Window,
        hooks::{Notice, Request, Service},
    },
    playback::{Control, Progress, State},
    sequence::{Block, Content, Document, MAX_BLOCKS, MAX_EVENTS},
};
use eframe::egui::{self, ViewportCommand as View};
use files::{CaptureMode, Files, Job, Reply, Target};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use strings::EN;

pub const MIN: [f32; 2] = [512., 454.];
pub const SMALL: [f32; 2] = [386., 62.];

#[derive(Default, Clone, Copy, PartialEq)]
enum Page {
    #[default]
    Main,
    Settings,
    Editor,
}
#[derive(Clone)]
enum Pending {
    Record,
    Open(Option<PathBuf>),
    Close,
    New,
    Layout,
}
enum Session {
    Idle,
    Recording(Instant, Arc<AtomicUsize>),
    Playback(Arc<Control>),
}
pub struct App {
    service: Service,
    files: Files,
    window: Window,
    cfg: Config,
    previous: Config,
    save_at: Option<Instant>,
    resize_at: Option<Instant>,
    doc: Option<Document>,
    dirty: bool,
    busy: bool,
    session: Session,
    last: Progress,
    page: Page,
    draft_keys: [u8; 4],
    binding: bool,
    #[cfg(target_os = "linux")]
    shared_shortcuts: bool,
    error: Option<String>,
    pending: Option<Pending>,
    exit: bool,
}
impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        cfg: Config,
        mut error: Option<String>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let ctx = &cc.egui_ctx;
        paint::theme(ctx);
        let window = match cc.window_handle()?.as_raw() {
            #[cfg(windows)]
            RawWindowHandle::Win32(h) => Window(h.hwnd.get()),
            #[cfg(target_os = "linux")]
            RawWindowHandle::Xlib(h) => Window(h.window as u32),
            #[cfg(target_os = "linux")]
            RawWindowHandle::Xcb(h) => Window(h.window.get()),
            _ => return Err("Unsupported window system".into()),
        };
        if let Some(pos) = cfg.position {
            window.restore_position(pos)
        }
        if let Err(e) = window.appearance(cfg.pinned, cfg.opacity) {
            error = Some(e)
        }
        let service = Service::start(window, cfg.hotkeys, cfg.tray, ctx.clone())?;
        let files = Files::new(window, ctx.clone())?;
        Ok(Self {
            service,
            files,
            window,
            draft_keys: cfg.hotkeys,
            previous: cfg.clone(),
            cfg,
            save_at: None,
            resize_at: None,
            doc: None,
            dirty: false,
            busy: false,
            session: Session::Idle,
            last: Progress::default(),
            page: Page::Main,
            binding: false,
            #[cfg(target_os = "linux")]
            shared_shortcuts: false,
            error,
            pending: None,
            exit: false,
        })
    }
    fn idle(&self) -> bool {
        matches!(self.session, Session::Idle) && !self.busy && !self.binding
    }
    fn progress(&self) -> Progress {
        match &self.session {
            Session::Idle => Progress {
                state: State::Idle,
                total: (!self.cfg.options.forever).then_some(self.cfg.options.cycles),
                name: self
                    .doc
                    .as_ref()
                    .map(|d| d.name.clone())
                    .unwrap_or_default(),
                ..self.last.clone()
            },
            Session::Recording(start, _) => Progress {
                state: State::Recording,
                elapsed: start.elapsed(),
                name: "New recording".into(),
                ..Default::default()
            },
            Session::Playback(c) => c.snapshot(),
        }
    }
    fn count(&self) -> usize {
        match &self.session {
            Session::Recording(_, n) => n.load(Ordering::Relaxed),
            _ => self.doc.as_ref().map_or(0, Document::events),
        }
    }
    fn toggle_compact(&mut self, ctx: &egui::Context) {
        self.cfg.compact = !self.cfg.compact;
        let small = self.cfg.compact;
        self.resize_at = Some(Instant::now() + Duration::from_millis(400));
        ctx.send_viewport_cmd(View::Maximized(false));
        ctx.send_viewport_cmd(View::Resizable(!small));
        ctx.send_viewport_cmd(View::MinInnerSize(if small { SMALL } else { MIN }.into()));
        ctx.send_viewport_cmd(View::InnerSize(
            if small { SMALL } else { self.cfg.size }.into(),
        ));
    }
    fn stop(&self) {
        match &self.session {
            Session::Recording(..) => self.service.send(Request::Stop),
            Session::Playback(c) => c.stop(),
            _ => {}
        }
    }
    fn command(&mut self, cmd: Command, ctx: &egui::Context) {
        match cmd {
            Command::Stop => self.stop(),
            Command::Pause => {
                if let Session::Playback(c) = &self.session {
                    c.toggle()
                }
            }
            Command::Record if matches!(self.session, Session::Recording(..)) => self.stop(),
            _ if !self.idle() || self.pending.is_some() => {}
            Command::Record => self.ask(Pending::Record, ctx),
            Command::Play => {
                if let Some(doc) = &self.doc
                    && doc.ready()
                {
                    if let Err(e) = doc.validate() {
                        self.error = Some(e);
                        return;
                    }
                    let (desktop, monitors) = native::layout();
                    let mismatch = doc
                        .blocks()
                        .iter()
                        .flat_map(Block::tracks)
                        .any(|t| t.desktop != desktop || t.monitors != monitors);
                    if mismatch
                        && doc
                            .blocks()
                            .iter()
                            .any(|b| matches!(b, Block::WaitImage { .. }))
                    {
                        self.error =
                            Some("Visual waits require the original monitor layout.".into());
                        return;
                    }
                    if mismatch {
                        self.ask(Pending::Layout, ctx)
                    } else {
                        self.execute(Pending::Layout, ctx)
                    }
                } else {
                    self.error = Some("Record or open a macro first.".into());
                }
            }
        }
    }
    fn ask(&mut self, action: Pending, ctx: &egui::Context) {
        if self.dirty || matches!(action, Pending::Layout) {
            if self.cfg.compact {
                self.toggle_compact(ctx)
            }
            if !self.window.is_visible() {
                self.window.show_from_tray()
            }
            self.pending = Some(action);
        } else {
            self.execute(action, ctx)
        }
    }
    fn execute(&mut self, action: Pending, ctx: &egui::Context) {
        self.error = None;
        match action {
            Pending::Close => {
                self.exit = true;
                ctx.send_viewport_cmd(View::Close)
            }
            Pending::New => {
                self.doc = Some(Document::new(
                    "New sequence",
                    Content::Sequence { blocks: vec![] },
                ));
                self.last = Progress::default();
                self.dirty = false;
                self.page = Page::Editor;
            }
            Pending::Open(path) => self.file(Job::Open(path, Target::Main)),
            Pending::Record => {
                self.page = Page::Main;
                let n = Arc::new(AtomicUsize::new(0));
                self.session = Session::Recording(Instant::now(), n.clone());
                self.service.send(Request::Record(n));
            }
            Pending::Layout => {
                self.page = Page::Main;
                if let Some(doc) = &self.doc {
                    let options = self.cfg.options;
                    let ctrl = Arc::new(Control::new(options, doc.name.clone()));
                    self.service.send(Request::Play(
                        doc.blocks(),
                        options,
                        ctrl.clone(),
                        self.cfg.hide_on_play,
                    ));
                    self.session = Session::Playback(ctrl);
                }
            }
        }
    }
    fn file(&mut self, job: Job) {
        self.error = None;
        self.busy = self.files.send(job);
        if !self.busy {
            self.error = Some("File worker unavailable.".into())
        }
    }
    fn save(&mut self) {
        if let Some(d) = &self.doc
            && d.ready()
        {
            self.file(Job::Save(d.clone()))
        }
    }
    fn opened(&mut self, doc: Document, target: Target) -> Result<(), String> {
        if matches!(target, Target::Main) {
            self.doc = Some(doc);
            self.page = Page::Main;
            self.last = Progress::default();
            self.dirty = false;
            return Ok(());
        }
        let Content::Macro { track } = doc.content else {
            return Err("Choose a single macro for this block.".into());
        };
        let Some(Document {
            content: Content::Sequence { blocks },
            ..
        }) = &mut self.doc
        else {
            return Err("No sequence selected.".into());
        };
        if let Target::Recovery(block, watcher) = target {
            let Some(Block::WaitImage { watchers, .. }) = blocks.get_mut(block) else {
                return Err("Visual wait no longer exists.".into());
            };
            let Some(w) = watchers.get_mut(watcher) else {
                return Err("Watcher no longer exists.".into());
            };
            w.recovery = Some(track);
            self.dirty = true;
            return Ok(());
        }
        let existing: usize = blocks
            .iter()
            .filter_map(Block::track)
            .map(|t| t.events.len())
            .sum();
        let old = if let Target::Replace(i) = target {
            blocks
                .get(i)
                .and_then(Block::track)
                .map_or(0, |t| t.events.len())
        } else {
            0
        };
        if existing - old + track.events.len() > MAX_EVENTS {
            return Err("Sequence limit is 1,000,000 stored events.".into());
        }
        let name = doc.name;
        match target {
            Target::Insert(repeat) if blocks.len() < MAX_BLOCKS => blocks.push(if repeat {
                Block::Repeat {
                    name,
                    track,
                    count: 2,
                }
            } else {
                Block::Play { name, track }
            }),
            Target::Replace(i) if i < blocks.len() => {
                blocks[i] = match blocks[i] {
                    Block::Repeat { count, .. } => Block::Repeat { name, track, count },
                    _ => Block::Play { name, track },
                }
            }
            _ => return Err("Sequence block limit reached.".into()),
        }
        self.dirty = true;
        Ok(())
    }
    fn process(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.service.rx.try_recv() {
            match event {
                Notice::Shortcut(cmd) => self.command(cmd, ctx),
                Notice::Recorded(track) => {
                    if let Some(track) = track {
                        self.doc = Some(Document::new(
                            "Untitled macro",
                            Content::Macro {
                                track: Arc::new(track),
                            },
                        ));
                        self.dirty = true;
                        self.last = Progress::default();
                    } else {
                        self.error = Some("No input recorded outside Bacon Task.".into())
                    }
                    self.session = Session::Idle;
                }
                Notice::Finished(result) => {
                    self.last = self.progress();
                    self.last.left = Duration::ZERO;
                    self.session = Session::Idle;
                    if let Err(e) = result {
                        self.error = Some(e)
                    }
                }
                Notice::Bound(result) => {
                    self.binding = false;
                    match result {
                        Ok(()) => {
                            self.cfg.hotkeys = self.draft_keys;
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                #[cfg(target_os = "linux")]
                Notice::SharedShortcuts(shared) => self.shared_shortcuts = shared,
                Notice::Error(e) => self.error = Some(e),
            }
        }
        while let Ok(reply) = self.files.replies.try_recv() {
            if !matches!(reply, Reply::SettingsError(_)) {
                self.busy = false
            }
            match reply {
                Reply::Opened(path, doc, target) => match self.opened(doc, target) {
                    Ok(()) => self.cfg.touch(path),
                    Err(e) => self.error = Some(e),
                },
                Reply::Captured(block, watcher, mut pattern, preview) => {
                    if let Some(Document {
                        content: Content::Sequence { blocks },
                        version,
                        ..
                    }) = &mut self.doc
                        && let Some(Block::WaitImage {
                            pattern: target,
                            watchers,
                            ..
                        }) = blocks.get_mut(block)
                    {
                        let slot = if let Some(index) = watcher {
                            watchers.get_mut(index).map(|w| &mut w.pattern)
                        } else {
                            Some(target)
                        };
                        if let Some(slot) = slot {
                            if let Some(text) = &mut pattern.text {
                                *version = crate::sequence::VERSION;
                                if let Some(old_text) = slot.as_ref().and_then(|p| p.text.as_ref())
                                {
                                    text.clone_from(old_text);
                                }
                            }
                            *slot = Some(pattern);
                            self.dirty = true;
                            if let Some(preview) = preview {
                                let preview =
                                    preview.split_whitespace().collect::<Vec<_>>().join(" ");
                                self.error = Some(if preview.is_empty() {
                                    "OCR found no text now; enter the expected text and test when visible.".into()
                                } else {
                                    format!("OCR read: {preview}")
                                });
                            }
                        }
                    }
                }
                Reply::Saved(path) => {
                    self.cfg.touch(path);
                    self.dirty = false;
                }
                Reply::Failure(e) | Reply::SettingsError(e) => self.error = Some(e),
                Reply::Cancelled => {}
            }
        }
    }
    fn preferences(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        #[cfg(windows)]
        let position = self.window.position();
        #[cfg(target_os = "linux")]
        let position = ctx.input(|i| {
            i.viewport().outer_rect.map(|r| {
                let scale = i.viewport().native_pixels_per_point.unwrap_or(1.0);
                [
                    (r.left() * scale).round() as i32,
                    (r.top() * scale).round() as i32,
                ]
            })
        });
        if self.resize_at.is_none_or(|t| now >= t)
            && let Some(p) = position
        {
            self.cfg.position = Some(p);
            if !self.cfg.compact
                && let Some(r) = ctx.input(|i| i.viewport().inner_rect)
                && r.width() >= MIN[0]
                && r.height() >= MIN[1]
            {
                self.cfg.size = r.size().into();
            }
        }
        if self.cfg != self.previous {
            if (self.cfg.pinned, self.cfg.opacity) != (self.previous.pinned, self.previous.opacity)
                && let Err(e) = self.window.appearance(self.cfg.pinned, self.cfg.opacity)
            {
                self.error = Some(e)
            }
            if self.cfg.tray != self.previous.tray {
                self.service.send(Request::Tray(self.cfg.tray))
            }
            if self.cfg.options != self.previous.options {
                self.last = Progress::default()
            }
            self.previous = self.cfg.clone();
            self.save_at = Some(now + Duration::from_millis(450));
        }
        if let Some(at) = self.save_at {
            if now >= at {
                self.files.send(Job::Settings(self.cfg.clone()));
                self.save_at = None;
            } else {
                ctx.request_repaint_after(at - now)
            }
        }
    }
}
impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.process(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.exit {
            self.stop();
            if self.dirty || self.busy || !matches!(self.session, Session::Idle) {
                ctx.send_viewport_cmd(View::CancelClose);
                if !self.busy {
                    self.pending = Some(Pending::Close);
                    if self.cfg.compact {
                        self.toggle_compact(ctx)
                    }
                }
            }
        }
        if !matches!(self.session, Session::Idle) {
            let interval = match self.progress().state {
                State::Waiting | State::Paused => 250,
                _ => 80,
            };
            ctx.request_repaint_after(Duration::from_millis(interval))
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(paint::BG)
                    .inner_margin(if self.cfg.compact { 10 } else { 16 }),
            )
            .show(ui, |ui| {
                if self.cfg.compact {
                    self.compact(ui)
                } else {
                    ui.add_enabled_ui(!self.busy, |ui| match self.page {
                        Page::Main => self.main_page(ui),
                        Page::Settings => self.settings(ui),
                        Page::Editor => self.editor(ui),
                    });
                    self.message(ui);
                }
            });
        self.confirm(&ctx);
        self.preferences(&ctx);
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.stop();
        if self.save_at.is_some() || self.cfg != self.previous {
            self.files.send(Job::Settings(self.cfg.clone()));
        }
    }
}
