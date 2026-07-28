//! Background snapshot thread.
//!
//! Periodically saves simulation state to disk using bincode
//! serialization.  Only the genome data and essential metadata are
//! saved — enough to reconstruct the population on resume.
//!
//! Snapshots are rotated: at most `SNAPSHOT_MAX_FILES` are kept.

#![allow(dead_code)]

use crate::config;
use crate::simulation::SnapshotCommand;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

/// Complete simulation state saved to disk.
#[derive(Debug, Serialize, Deserialize)]
pub struct Snapshot {
    /// Tick when this snapshot was taken.
    pub tick: u64,
    /// RNG seed (for reproducibility; we don't serialise RNG state).
    pub rng_seed: u64,
    /// Total organisms ever born.
    pub total_born: u64,
    /// Total organisms ever died.
    pub total_died: u64,
    /// Version of the snapshot format.
    pub format_version: u32,
    /// Genome data: (organism index, genome as u8 bytes).
    /// The genome is stored as raw u8 bytes where each byte is
    /// `instruction as u8`.
    pub genome_data: Vec<(usize, Vec<u8>)>,
    /// Positions: (organism index, x, y).
    pub positions: Vec<(usize, usize, usize)>,
}

pub fn run_snapshot(
    snapshot_rx: mpsc::Receiver<SnapshotCommand>,
    running: Arc<AtomicBool>,
) {
    // Ensure snapshot directory exists.
    let snap_dir = PathBuf::from(config::SNAPSHOT_DIR);
    let _ = fs::create_dir_all(&snap_dir);

    while running.load(Ordering::Relaxed) {
        match snapshot_rx.recv_timeout(std::time::Duration::from_millis(1000)) {
            Ok(SnapshotCommand::Save {
                tick,
                rng_seed,
                total_born,
                total_died,
                genome_data,
                positions,
            }) => {
                let snapshot = Snapshot {
                    tick,
                    rng_seed,
                    total_born,
                    total_died,
                    format_version: 1,
                    genome_data,
                    positions,
                };

                // Write to a temp file, then rename (atomic on most OS).
                let filename = format!("{}-{:012}.snap", config::SNAPSHOT_PREFIX, tick);
                let tmp_path = snap_dir.join(format!(".{}.tmp", filename));
                let final_path = snap_dir.join(&filename);

                match File::create(&tmp_path) {
                    Ok(file) => {
                        let mut writer = BufWriter::new(file);
                        if bincode::serialize_into(&mut writer, &snapshot).is_ok() {
                            let _ = writer.flush();
                            let _ = fs::rename(&tmp_path, &final_path);
                            eprintln!(
                                "[快照] 已保存 tick {} → {}",
                                tick,
                                final_path.display()
                            );
                        } else {
                            let _ = fs::remove_file(&tmp_path);
                            eprintln!("[快照] 序列化失败 tick {}", tick);
                        }
                    }
                    Err(e) => {
                        eprintln!("[快照] 创建文件失败: {}", e);
                    }
                }

                // Rotate old snapshots.
                cleanup_old_snapshots(&snap_dir);
            }
            Ok(SnapshotCommand::Shutdown) => {
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // Check running flag again.
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break;
            }
        }
    }
}

fn cleanup_old_snapshots(snap_dir: &PathBuf) {
    let mut entries: Vec<_> = match fs::read_dir(snap_dir) {
        Ok(iter) => iter
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .map(|n| {
                        n.starts_with(config::SNAPSHOT_PREFIX) && n.ends_with(".snap")
                    })
                    .unwrap_or(false)
            })
            .collect(),
        Err(_) => return,
    };

    // Sort by filename (which includes tick number), oldest first.
    entries.sort_by_key(|e| e.file_name());

    while entries.len() > config::SNAPSHOT_MAX_FILES {
        if let Some(oldest) = entries.first() {
            let _ = fs::remove_file(oldest.path());
            entries.remove(0);
        } else {
            break;
        }
    }
}

/// Try to load the most recent snapshot, if any.
pub fn load_latest_snapshot() -> Option<Snapshot> {
    let snap_dir = PathBuf::from(config::SNAPSHOT_DIR);
    if !snap_dir.exists() {
        return None;
    }

    let mut entries: Vec<_> = match fs::read_dir(&snap_dir) {
        Ok(iter) => iter
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .map(|n| {
                        n.starts_with(config::SNAPSHOT_PREFIX) && n.ends_with(".snap")
                    })
                    .unwrap_or(false)
            })
            .collect(),
        Err(_) => return None,
    };

    if entries.is_empty() {
        return None;
    }

    // Sort by filename descending (newest first).
    entries.sort_by_key(|e| std::cmp::Reverse(e.file_name()));

    for entry in &entries {
        match File::open(entry.path()) {
            Ok(file) => {
                match bincode::deserialize_from::<_, Snapshot>(file) {
                    Ok(snapshot) => {
                        eprintln!(
                            "[快照] 加载快照 tick {} ({})",
                            snapshot.tick,
                            entry.path().display()
                        );
                        return Some(snapshot);
                    }
                    Err(e) => {
                        eprintln!(
                            "[快照] 反序列化失败 {}: {}",
                            entry.path().display(),
                            e
                        );
                    }
                }
            }
            Err(e) => {
                eprintln!("[快照] 打开文件失败 {}: {}", entry.path().display(), e);
            }
        }
    }

    None
}
