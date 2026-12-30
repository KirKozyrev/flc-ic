use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{OnceLock, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

static LOG: OnceLock<mpsc::SyncSender<Value>> = OnceLock::new();

pub(super) fn start(dir: &Path) -> io::Result<()> {
    if LOG.get().is_some() {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let path = dir.join("events.jsonl");
    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
    let (tx, rx) = mpsc::sync_channel::<Value>(256);
    std::thread::Builder::new()
        .name("poc-log".into())
        .spawn(move || {
            let mut length = file.metadata().map_or(0, |m| m.len());
            for event in rx {
                if length >= 2 * 1024 * 1024 {
                    drop(file);
                    if fs::rename(&path, path.with_extension("previous.jsonl")).is_err() {
                        break;
                    }
                    let Ok(next) = fs::File::create(&path) else {
                        break;
                    };
                    file = next;
                    length = 0;
                }
                let line = format!("{event}\n");
                if file.write_all(line.as_bytes()).is_err() {
                    break;
                }
                length += line.len() as u64;
            }
        })?;
    let _ = LOG.set(tx);
    Ok(())
}

pub(super) fn event(name: &'static str, request: u64, details: Value) {
    if let Some(tx) = LOG.get() {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let _ = tx.try_send(json!({
            "event": name, "unix_ms": timestamp.as_millis() as u64,
            "request": request, "details": details
        }));
    }
}
