//! How much of ACE-Music-V1-Flash is on disk.
//!
//! `acemusic download --dry-run --json` reports the planned size. A directory
//! walk reports the bytes already here, including unfinished `.part` files.
//! Neither call starts a download.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use studio_core::WorkerEvent;

const PIECES: [&str; 4] = ["lm", "drafter", "dit", "decoder"];
const WEIGHT_FILE_BYTES: u64 = 1_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelDisk {
    pub present_bytes: u64,
    pub partial: bool,
    pub looks_complete: bool,
}

pub fn default_model_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let path = PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("acemusic")
        .join("models");
    path.is_dir().then_some(path)
}

pub fn inspect_dir(root: &Path) -> ModelDisk {
    let mut present_bytes = 0_u64;
    let mut part_files = false;
    walk(root, &mut present_bytes, &mut part_files);
    let pieces_ready = PIECES
        .iter()
        .all(|piece| piece_has_weight(&root.join(piece)));
    // A leftover lock is not a download. `.part` files are.
    let looks_complete = pieces_ready && !part_files;
    let lock = root.join(".acemusic-download.lock").is_file();
    let partial = !looks_complete && (part_files || lock || present_bytes > 0);
    ModelDisk {
        present_bytes,
        partial,
        looks_complete,
    }
}

fn piece_has_weight(dir: &Path) -> bool {
    let mut found = false;
    walk_weight(dir, &mut found);
    found
}

fn walk_weight(dir: &Path, found: &mut bool) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            walk_weight(&path, found);
        } else if meta.is_file() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.ends_with(".part") && meta.len() >= WEIGHT_FILE_BYTES {
                *found = true;
            }
        }
    }
}

fn walk(dir: &Path, present: &mut u64, partial: &mut bool) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            walk(&path, present, partial);
        } else if meta.is_file() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name == ".acemusic-download.lock" {
                continue;
            }
            if name.ends_with(".part") {
                *partial = true;
            }
            *present = present.saturating_add(meta.len());
        }
    }
}

pub fn parse_download_report(body: &str) -> Option<(PathBuf, u64, u64, bool)> {
    let value: serde_json::Value = serde_json::from_str(body.trim()).ok()?;
    let models = value.get("models")?.as_str()?.to_string();
    let bytes = value.get("bytes")?.as_u64()?;
    let remaining = value.get("remaining_bytes")?.as_u64()?;
    let downloaded = value
        .get("downloaded")
        .and_then(|flag| flag.as_bool())
        .unwrap_or(false);
    Some((
        PathBuf::from(models),
        bytes,
        remaining,
        downloaded || remaining == 0,
    ))
}

pub fn probe_download(bin: &Path, models: Option<&Path>) -> io::Result<(PathBuf, u64, bool)> {
    let mut command = crate::mac::native_command(bin);
    command
        .args(["download", "--dry-run", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(models) = models {
        command.arg("--models").arg(models);
    }
    let output = command.output()?;
    if !output.status.success() {
        return Err(io::Error::new(ErrorKind::Other, "download status failed"));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (dir, total, _remaining, ready) = parse_download_report(&text)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "download status"))?;
    Ok((dir, total, ready))
}

/// Publish byte counts until the files look complete or `stop` is set.
/// The dry-run probe is slow, so the directory is measured between probes.
pub fn watch(
    bin: PathBuf,
    models: Option<PathBuf>,
    mut dir: Option<PathBuf>,
    total: Arc<AtomicU64>,
    ready: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    output: Arc<Mutex<impl std::io::Write + Send + 'static>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut last_present = u64::MAX;
        let mut last_total = u64::MAX;
        let mut next_probe = Instant::now();
        loop {
            if stop.load(Ordering::Relaxed) || ready.load(Ordering::Acquire) {
                return;
            }
            if let Some(root) = dir.clone() {
                let disk = inspect_dir(&root);
                if disk.looks_complete {
                    publish_ready(&total, &ready, &output, disk.present_bytes);
                    return;
                }
                let planned = total.load(Ordering::Acquire);
                if disk.partial && (disk.present_bytes != last_present || planned != last_total) {
                    last_present = disk.present_bytes;
                    last_total = planned;
                    let _ = crate::emit(
                        &output,
                        &WorkerEvent::Weights {
                            total_bytes: planned,
                            present_bytes: disk.present_bytes,
                        },
                    );
                }
            }
            if next_probe <= Instant::now() {
                next_probe = Instant::now() + Duration::from_secs(8);
                if let Ok((reported, bytes, done)) = probe_download(&bin, models.as_deref()) {
                    if reported.is_dir() {
                        dir = Some(reported);
                    }
                    total.store(bytes, Ordering::Release);
                    if done {
                        publish_ready(&total, &ready, &output, bytes);
                        return;
                    }
                }
            }
            if sleep_stop(&stop, Duration::from_millis(400)) {
                return;
            }
        }
    })
}

fn publish_ready(
    total: &AtomicU64,
    ready: &AtomicBool,
    output: &Mutex<impl std::io::Write>,
    present: u64,
) {
    let bytes = total.load(Ordering::Acquire).max(present).max(1);
    total.store(bytes, Ordering::Release);
    ready.store(true, Ordering::Release);
    let _ = crate::emit(
        output,
        &WorkerEvent::Weights {
            total_bytes: bytes,
            present_bytes: bytes,
        },
    );
}

fn sleep_stop(stop: &AtomicBool, total: Duration) -> bool {
    let step = Duration::from_millis(50);
    let mut left = total;
    while !left.is_zero() {
        if stop.load(Ordering::Relaxed) {
            return true;
        }
        let slice = step.min(left);
        thread::sleep(slice);
        left = left.saturating_sub(slice);
    }
    stop.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_names_the_folder_and_the_byte_counts() {
        let body = r#"{"models":"/models","source":"huggingface","repository":"ACE-Music/ACE-Music-V1-Flash","folders":["lm","drafter","dit","decoder"],"bytes":1000,"remaining_bytes":250,"downloaded":false}"#;
        let (dir, total, remaining, ready) = parse_download_report(body).unwrap();
        assert_eq!(dir, PathBuf::from("/models"));
        assert_eq!(total, 1000);
        assert_eq!(remaining, 250);
        assert!(!ready);
        let done = r#"{"models":"/models","bytes":10,"remaining_bytes":0,"downloaded":true}"#;
        assert!(parse_download_report(done).unwrap().3);
    }

    #[test]
    fn part_files_are_a_download_and_four_weights_are_complete() {
        let root = std::env::temp_dir().join(format!("studio-weights-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("dit")).unwrap();
        fs::write(
            root.join("dit").join("weights.safetensors.abc.part"),
            vec![1_u8; 32],
        )
        .unwrap();
        let partial = inspect_dir(&root);
        assert!(partial.partial);
        assert!(!partial.looks_complete);
        assert_eq!(partial.present_bytes, 32);

        let whole =
            std::env::temp_dir().join(format!("studio-weights-whole-{}", std::process::id()));
        let _ = fs::remove_dir_all(&whole);
        for piece in PIECES {
            let dir = whole.join(piece);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("weights.safetensors"),
                vec![2_u8; WEIGHT_FILE_BYTES as usize],
            )
            .unwrap();
        }
        let complete = inspect_dir(&whole);
        assert!(!complete.partial);
        assert!(complete.looks_complete);

        fs::write(whole.join(".acemusic-download.lock"), []).unwrap();
        let locked = inspect_dir(&whole);
        assert!(locked.looks_complete, "a stale lock is not a download");
        assert!(!locked.partial);

        fs::write(whole.join("dit").join("weights.safetensors.extra.part"), [1]).unwrap();
        let still = inspect_dir(&whole);
        assert!(still.partial);
        assert!(!still.looks_complete);

        let only_lock = root.join("lock-only");
        fs::create_dir_all(&only_lock).unwrap();
        fs::write(only_lock.join(".acemusic-download.lock"), []).unwrap();
        let waiting = inspect_dir(&only_lock);
        assert!(waiting.partial);
        assert!(!waiting.looks_complete);

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&whole);
    }
}
