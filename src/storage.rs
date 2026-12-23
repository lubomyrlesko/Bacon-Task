use crate::{config::Config, sequence::Document};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
};

const MAX_FILE: u64 = 256 * 1024 * 1024;
fn read<T: DeserializeOwned>(path: &Path, limit: u64) -> Result<T, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > limit {
        return Err("File is too large.".into());
    }
    let mut reader = BufReader::new(file.take(limit + 1));
    let value = serde_json::from_reader(&mut reader).map_err(|e| format!("Invalid JSON: {e}"))?;
    if reader.get_ref().limit() == 0 {
        return Err("File is too large.".into());
    }
    Ok(value)
}

fn write<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let parent = path.parent().ok_or("Invalid location.")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = parent.join(format!(".bacon-{}-{nonce}.tmp", std::process::id()));
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = BufWriter::new(
        options
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| e.to_string())?,
    );
    let result = (|| -> std::io::Result<()> {
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b" ");
        value.serialize(&mut serde_json::Serializer::with_formatter(
            &mut out, formatter,
        ))?;
        out.write_all(b"\n")?;
        out.flush()?;
        out.get_ref().sync_all()?;
        if out.get_ref().metadata()?.len() > MAX_FILE {
            return Err(std::io::Error::other("File exceeds 256 MiB."));
        }
        drop(out);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.map_err(|e| e.to_string())
}
pub fn load(path: &Path) -> Result<Document, String> {
    let doc: Document = read(path, MAX_FILE)?;
    doc.validate()?;
    Ok(doc)
}
pub fn save(path: &Path, doc: &Document) -> Result<(), String> {
    doc.validate()?;
    write(path, doc)
}
#[cfg(target_os = "linux")]
fn config_file() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })
        .unwrap_or_else(|| PathBuf::from("/dev/null"))
        .join("bacon-task/settings.json")
}
#[cfg(target_os = "linux")]
pub(crate) fn linux_instance_guard() -> Result<File, String> {
    use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
    let path = config_file().with_file_name("instance.lock");
    let parent = path.parent().ok_or("Invalid settings location")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&path)
        .map_err(|e| e.to_string())?;
    // SAFETY: the file descriptor remains valid and the lock is released on drop.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let e = std::io::Error::last_os_error();
        return Err(if e.kind() == std::io::ErrorKind::WouldBlock {
            "Bacon Task is already running. Close the other instance first.".into()
        } else {
            format!("Cannot lock Bacon Task instance: {e}")
        });
    }
    Ok(file)
}

#[cfg(windows)]
fn config_file() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("BaconTask/settings.json")
}
pub fn settings() -> (Config, Option<String>) {
    let path = config_file();
    if !path.exists() {
        return (Config::default(), None);
    }
    match read::<Config>(&path, 1024 * 1024) {
        Ok(mut config) => {
            config.sanitize();
            (config, None)
        }
        Err(e) => (Config::default(), Some(format!("Settings reset: {e}"))),
    }
}
pub fn persist(config: &Config) -> Result<(), String> {
    write(&config_file(), config)
}
