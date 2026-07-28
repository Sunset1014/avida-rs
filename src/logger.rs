//! Background logging thread with file rotation.
//!
//! Receives log commands via a channel and writes them to disk.
//! Rotates log files when they exceed `LOG_MAX_FILE_SIZE`, keeping
//! at most `LOG_MAX_FILES` historical files.  Never blocks the
//! simulation thread — if the channel is full, log entries are
//! dropped (stats are periodic anyway, so the next one will arrive).

use crate::config;
use crate::simulation::LogCommand;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn run_logger(
    log_rx: mpsc::Receiver<LogCommand>,
    running: Arc<AtomicBool>,
) {
    // Ensure log directory exists.
    let log_dir = PathBuf::from(config::LOG_DIR);
    let _ = fs::create_dir_all(&log_dir);

    let mut current_file = create_new_log_file(&log_dir);
    let mut bytes_written: u64 = 0;

    while running.load(Ordering::Relaxed) {
        // Block for a short time, then check running flag.
        match log_rx.recv_timeout(std::time::Duration::from_millis(500)) {
            Ok(LogCommand::Stats(stats)) => {
                let line = format!(
                    "[{}] tick={} pop={} born={} died={} births_t={} deaths_t={} tasks_t={} avg_genome={:.1} avg_age={:.1} divs={} tasks={}\n",
                    timestamp(),
                    stats.tick,
                    stats.population,
                    stats.total_born,
                    stats.total_died,
                    stats.births_this_tick,
                    stats.deaths_this_tick,
                    stats.tasks_completed_this_tick,
                    stats.avg_genome_length,
                    stats.avg_age,
                    stats.total_divisions,
                    stats.total_tasks_completed,
                );
                let line_bytes = line.as_bytes();
                let _ = current_file.write_all(line_bytes);
                bytes_written += line_bytes.len() as u64;

                // Rotate if needed.
                if bytes_written >= config::LOG_MAX_FILE_SIZE {
                    let _ = current_file.flush();
                    current_file = create_new_log_file(&log_dir);
                    bytes_written = 0;
                    // Clean up old files.
                    cleanup_old_logs(&log_dir);
                }
            }
            Ok(LogCommand::Event(msg)) => {
                let line = format!("[{}] EVENT: {}\n", timestamp(), msg);
                let line_bytes = line.as_bytes();
                let _ = current_file.write_all(line_bytes);
                bytes_written += line_bytes.len() as u64;
            }
            Ok(LogCommand::Shutdown) => {
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Periodically flush.
                let _ = current_file.flush();
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break;
            }
        }
    }

    // Final flush.
    let _ = current_file.flush();
}

fn create_new_log_file(log_dir: &PathBuf) -> BufWriter<File> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let filename = format!("avida-{}.log", ts);
    let path = log_dir.join(&filename);
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .unwrap_or_else(|_| {
            // Fallback: try a simpler name.
            let fallback = log_dir.join("avida.log");
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(fallback)
                .expect("Failed to create log file")
        });
    BufWriter::with_capacity(64 * 1024, file) // 64 KiB buffer
}

fn cleanup_old_logs(log_dir: &PathBuf) {
    let mut entries: Vec<_> = match fs::read_dir(log_dir) {
        Ok(iter) => iter
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .map(|n| n.starts_with("avida-") && n.ends_with(".log"))
                    .unwrap_or(false)
            })
            .collect(),
        Err(_) => return,
    };

    // Sort by modification time, oldest first.
    entries.sort_by_key(|e| {
        e.metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
    });

    // Remove excess files.
    while entries.len() > config::LOG_MAX_FILES {
        if let Some(oldest) = entries.first() {
            let _ = fs::remove_file(oldest.path());
            entries.remove(0);
        } else {
            break;
        }
    }
}

fn timestamp() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = ts.as_secs();
    let hours = (secs / 3600) % 24;
    let minutes = (secs / 60) % 60;
    let seconds = secs % 60;
    format!("{:02}:{:02}:{:02}", hours, minutes, seconds)
}
