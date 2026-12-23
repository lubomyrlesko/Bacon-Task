use crate::{
    config::Config,
    native::{self, Window},
    sequence::Document,
    storage,
};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
};

#[derive(Clone, Copy)]
pub enum Target {
    Main,
    Insert(bool),
    Replace(usize),
    Recovery(usize, usize),
}
#[derive(Clone, Copy)]
pub enum CaptureMode {
    Image,
    Text,
    FullScreen,
}
pub enum Job {
    Save(Document),
    Open(Option<PathBuf>, Target),
    Settings(Config),
    Capture(usize, Option<usize>, CaptureMode),
    Quit,
}
pub enum Reply {
    Opened(PathBuf, Document, Target),
    Saved(PathBuf),
    Captured(usize, Option<usize>, crate::vision::Pattern, Option<String>),
    Cancelled,
    Failure(String),
    SettingsError(String),
}
pub struct Files {
    tx: Sender<Job>,
    pub replies: Receiver<Reply>,
    thread: Option<JoinHandle<()>>,
}
impl Files {
    pub fn new(window: Window, ctx: eframe::egui::Context) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let (reply, replies) = mpsc::channel();
        let thread = thread::Builder::new().name("files".into()).spawn(move || {
            while let Ok(job) = rx.recv() {
                let result = match job {
                    Job::Settings(c) => match storage::persist(&c) {
                        Ok(()) => continue,
                        Err(e) => Reply::SettingsError(e),
                    },
                    Job::Quit => break,
                    other => file_job(window, other).unwrap_or_else(Reply::Failure),
                };
                if reply.send(result).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        })?;
        Ok(Self {
            tx,
            replies,
            thread: Some(thread),
        })
    }
    pub fn send(&self, job: Job) -> bool {
        self.tx.send(job).is_ok()
    }
}
impl Drop for Files {
    fn drop(&mut self) {
        self.send(Job::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
fn file_job(window: Window, job: Job) -> Result<Reply, String> {
    match job {
        Job::Open(path, target) => {
            let path = match path {
                Some(p) => Some(p),
                None => native::file_dialog(window, false)?,
            };
            if let Some(path) = path {
                let doc = storage::load(&path)?;
                return Ok(Reply::Opened(path, doc, target));
            }
        }
        Job::Capture(block, watcher, mode) => {
            thread::sleep(std::time::Duration::from_secs(4));
            let (pattern, preview) = match mode {
                CaptureMode::Image => (crate::vision::capture()?, None),
                CaptureMode::Text => {
                    let pattern = crate::vision::capture_text()?;
                    let recognized = crate::vision::read_text(pattern.rect)?;
                    (pattern, Some(recognized))
                }
                CaptureMode::FullScreen => {
                    let pattern = crate::vision::capture_full_text()?;
                    let recognized = crate::vision::read_screen_text(pattern.rect)?;
                    (pattern, Some(recognized))
                }
            };
            return Ok(Reply::Captured(block, watcher, pattern, preview));
        }
        Job::Save(doc) => {
            if let Some(path) = native::file_dialog(window, true)? {
                storage::save(&path, &doc)?;
                return Ok(Reply::Saved(path));
            }
        }
        _ => unreachable!(),
    }
    Ok(Reply::Cancelled)
}
