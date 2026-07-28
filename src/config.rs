//! Centralized configuration constants for the Avida-rs simulator.
//!
//! All tunable parameters live here. Change nothing elsewhere to
//! adjust simulation behavior. Constants are grouped by subsystem.

#![allow(dead_code)]

use std::time::Duration;

// ── World ───────────────────────────────────────────────────────────

/// Width of the toroidal 2D grid.
pub const WORLD_WIDTH: usize = 50;
/// Height of the toroidal 2D grid.
pub const WORLD_HEIGHT: usize = 50;
/// Total cells in the grid.
pub const WORLD_SIZE: usize = WORLD_WIDTH * WORLD_HEIGHT;

// ── Organism ────────────────────────────────────────────────────────

/// Maximum genome length (instructions).  Genomes that grow beyond
/// this via insertion mutations are truncated (last instruction
/// dropped).
pub const MAX_GENOME_LENGTH: usize = 256;
/// Minimum genome length after deletions.
pub const MIN_GENOME_LENGTH: usize = 8;
/// Initial genome length for the seed organism.
pub const INITIAL_GENOME_LENGTH: usize = 100;
/// Maximum stack depth per virtual CPU.
pub const CPU_STACK_SIZE: usize = 16;
/// Size of the offspring genome copy buffer (the "copy region").
pub const OFFSPRING_BUFFER_SIZE: usize = MAX_GENOME_LENGTH;

// ── Execution ───────────────────────────────────────────────────────

/// Base instruction executions per organism per tick.
pub const BASE_CYCLES_PER_TICK: u32 = 32;
/// Bonus cycles awarded for completing a logic task.
pub const TASK_BONUS_CYCLES: u32 = 64;
/// Maximum bonus cycles an organism can accumulate (prevents runaways).
pub const MAX_BONUS_CYCLES: u32 = 512;
/// Maximum bonus cycles spendable per tick (smooths consumption).
pub const MAX_BONUS_PER_TICK: u32 = 64;
/// How many ticks between task re-evaluations per organism.
pub const TASK_CHECK_INTERVAL: u64 = 100;

// ── Mutation ────────────────────────────────────────────────────────

/// Probability of a point mutation per copied instruction (1/N).
/// e.g. 100 means ~1% per site.
pub const POINT_MUTATION_RATE_DENOM: u32 = 100;
/// Probability of an insertion mutation per copied instruction (1/N).
pub const INSERTION_MUTATION_RATE_DENOM: u32 = 500;
/// Probability of a deletion mutation per copied instruction (1/N).
pub const DELETION_MUTATION_RATE_DENOM: u32 = 500;

// ── Reproduction ────────────────────────────────────────────────────

/// Minimum genome fraction that must be copied before divide is
/// allowed (prevents empty-child reproduction).
pub const MIN_COPY_FRACTION: f64 = 0.5;
/// When a cell is occupied and all 8 neighbors are occupied,
/// the offspring replaces the oldest neighbor if that neighbor is
/// at least this many ticks old.
pub const MIN_NEIGHBOR_AGE_FOR_REPLACE: u64 = 5;

// ── Initialisation ──────────────────────────────────────────────────

/// Number of seed organisms placed at startup.
pub const INITIAL_POPULATION: usize = 200;
/// Fraction of world cells initially filled (0.0–1.0).
pub const INITIAL_FILL_FRACTION: f64 = 0.08; // 200/2500 ≈ 8 %

// ── UI ──────────────────────────────────────────────────────────────

/// TUI refresh interval — 500ms = 2 Hz, comfortable for human observation.
pub const TUI_REFRESH_INTERVAL: Duration = Duration::from_millis(500);
/// How many ticks between sending stats updates to background threads.
/// At ~30k ticks/sec this means ~300 updates/sec, but the TUI only
/// renders at 2 Hz so most are dropped harmlessly.  Still, 100-tick
/// batching reduces channel pressure from millions/sec to thousands/sec.
pub const STATS_UPDATE_INTERVAL_TICKS: u64 = 100;
/// Console stats print interval for headless mode (ticks).
pub const HEADLESS_STATS_INTERVAL_TICKS: u64 = 10_000;

// ── Logging ─────────────────────────────────────────────────────────

/// Directory for log files (created relative to CWD).
pub const LOG_DIR: &str = "logs";
/// Maximum size of a single log file before rotation (bytes).
pub const LOG_MAX_FILE_SIZE: u64 = 10 * 1024 * 1024; // 10 MiB
/// Maximum number of rotated log files to retain.
pub const LOG_MAX_FILES: usize = 5;
/// Log flush interval.
pub const LOG_FLUSH_INTERVAL: Duration = Duration::from_secs(5);

// ── Snapshots ───────────────────────────────────────────────────────

/// Directory for snapshot files.
pub const SNAPSHOT_DIR: &str = "snapshots";
/// Auto-snapshot interval (ticks).
pub const SNAPSHOT_INTERVAL_TICKS: u64 = 100_000;
/// Maximum snapshot files to retain.
pub const SNAPSHOT_MAX_FILES: usize = 3;
/// Snapshot filename prefix.
pub const SNAPSHOT_PREFIX: &str = "avida";
