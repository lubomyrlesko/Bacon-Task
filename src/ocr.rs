//! Optional local OCR via the Tesseract command-line executable.
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_uppercase)
        .collect()
}

pub fn matches(expected: &str, observed: &str) -> bool {
    let expected = words(expected);
    let observed = words(observed);
    !expected.is_empty()
        && observed
            .windows(expected.len())
            .any(|w| w == expected.as_slice())
}

fn executable() -> Command {
    #[cfg(windows)]
    {
        use std::{os::windows::process::CommandExt, path::PathBuf};
        let path = std::env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .map(|p| p.join("Tesseract-OCR").join("tesseract.exe"))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("tesseract.exe"));
        let mut command = Command::new(path);
        // CREATE_NO_WINDOW: do not flash a console over the target to be read.
        command.creation_flags(0x08000000);
        command
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("tesseract")
    }
}

pub fn recognize(rgb: &[u8], width: usize, height: usize) -> Result<String, String> {
    recognize_with_mode(rgb, width, height, "6")
}

pub fn recognize_screen(rgb: &[u8], width: usize, height: usize) -> Result<String, String> {
    // Sparse text mode locates labels anywhere in a full-screen screenshot.
    recognize_with_mode(rgb, width, height, "11")
}

fn recognize_with_mode(
    rgb: &[u8],
    width: usize,
    height: usize,
    page_mode: &str,
) -> Result<String, String> {
    if width == 0 || height == 0 || width > 1920 || height > 1080 || rgb.len() != width * height * 3
    {
        return Err("Invalid OCR image.".into());
    }
    // Raw PPM avoids new image dependencies and keeps screenshots out of files.
    let mut image = format!("P6\n{width} {height}\n255\n").into_bytes();
    image.extend_from_slice(rgb);
    let mut child = executable()
        .args(["stdin", "stdout", "-l", "eng", "--psm", page_mode])
        .env("OMP_THREAD_LIMIT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            format!("Cannot start optional OCR. Install Tesseract and English data: {e}")
        })?;
    let mut stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    // Read and write concurrently so a full pipe cannot stall the watchdog.
    let writer = thread::spawn(move || stdin.write_all(&image));
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.take(65536).read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            Ok(None) => break Err("OCR timed out; playback stopped.".to_string()),
            Err(e) => break Err(format!("OCR process failed: {e}")),
        }
    };
    if status.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let written = writer.join().map_err(|_| "OCR writer failed.")?;
    let read = reader.join().map_err(|_| "OCR reader failed.")?;
    if !status?.success() {
        return Err("Tesseract failed. Check that English OCR data is installed.".into());
    }
    written.map_err(|e| e.to_string())?;
    let output = read.map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&output).into_owned())
}

#[test]
fn text_match_is_case_and_punctuation_insensitive_but_not_partial() {
    assert!(matches("INSTA-MONKEY", "Insta MONKEY!"));
    assert!(matches("Level Up", "LEVEL\nUP 125"));
    assert!(!matches("UP", "GROUP"));
    assert!(!matches("level up", "Level Down"));
    assert!(!matches("", "anything"));
}

#[test]
#[ignore = "requires installed Tesseract with English data"]
fn tesseract_reads_generated_bitmap() {
    // A crisp 5×7 capital font, scaled 8x, built without a font dependency.
    let letters = [
        [
            "10000", "10000", "10000", "10000", "10000", "10000", "11111",
        ],
        [
            "11111", "10000", "10000", "11110", "10000", "10000", "11111",
        ],
        [
            "10001", "10001", "10001", "01010", "01010", "00100", "00100",
        ],
        [
            "11111", "10000", "10000", "11110", "10000", "10000", "11111",
        ],
        [
            "10000", "10000", "10000", "10000", "10000", "10000", "11111",
        ],
        [
            "00000", "00000", "00000", "00000", "00000", "00000", "00000",
        ],
        [
            "10001", "10001", "10001", "10001", "10001", "10001", "01110",
        ],
        [
            "11110", "10001", "10001", "11110", "10000", "10000", "10000",
        ],
    ];
    let (width, height) = (420, 100);
    let mut rgb = vec![255; width * height * 3];
    for (i, glyph) in letters.iter().enumerate() {
        for (y, row) in glyph.iter().enumerate() {
            for (x, pixel) in row.bytes().enumerate() {
                if pixel == b'1' {
                    for dy in 0..8 {
                        for dx in 0..8 {
                            let index = ((20 + y * 8 + dy) * width + 18 + i * 48 + x * 8 + dx) * 3;
                            rgb[index..index + 3].fill(0);
                        }
                    }
                }
            }
        }
    }
    let output = recognize(&rgb, width, height).unwrap();
    assert!(matches("LEVEL UP", &output), "OCR returned {output:?}");

    // Place the same text away from the center of a full-screen test image.
    let (screen_w, screen_h) = (1280, 720);
    let mut screen = vec![255; screen_w * screen_h * 3];
    for y in 0..height {
        let start = ((y + 400) * screen_w + 700) * 3;
        screen[start..start + width * 3].copy_from_slice(&rgb[y * width * 3..(y + 1) * width * 3]);
    }
    let output = recognize_screen(&screen, screen_w, screen_h).unwrap();
    assert!(
        matches("LEVEL UP", &output),
        "Full-screen OCR returned {output:?}"
    );
}
