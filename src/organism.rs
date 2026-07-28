//! Organism: the digital creature.
//!
//! Each organism = one genome + one virtual CPU + some metadata.
//! Organisms live in the population object pool (see `population.rs`)
//! and are referenced by `OrganismId` throughout the simulator.

use crate::cpu::Cpu;
use crate::types::Instruction;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Unique identifier for an organism within the population pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OrganismId(pub usize);

impl fmt::Display for OrganismId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "org#{}", self.0)
    }
}

/// A single digital organism.
///
/// The layout groups hot-path fields together for cache efficiency.
pub struct Organism {
    // ── Identity ──────────────────────────────────────────────
    /// Unique ID (index into the population pool).
    #[allow(dead_code)]
    pub id: OrganismId,
    /// Parent ID (OrganismId(0) = seed / no parent).
    #[allow(dead_code)]
    pub parent_id: OrganismId,

    // ── Genome ────────────────────────────────────────────────
    /// Executable instruction sequence.  Owned by this organism;
    /// offspring receive a mutated copy.
    pub genome: Vec<Instruction>,

    // ── CPU (hot path) ────────────────────────────────────────
    pub cpu: Cpu,

    // ── Lifecycle ─────────────────────────────────────────────
    /// Tick when this organism was born.
    pub birth_tick: u64,
    /// Age in ticks (updated by the evolution loop).
    pub age_ticks: u64,
    /// Generation depth: seed = 1, its children = 2, etc.
    pub generation: u64,
    /// True if the organism is alive (not dead / waiting for GC).
    pub alive: bool,

    // ── Fitness / merit (emergent, not assigned) ──────────────
    /// Total instructions executed (a rough proxy for activity).
    pub total_instructions_executed: u64,
    /// Number of times this organism successfully divided.
    pub divide_count: u64,
    /// Number of logic tasks completed.
    pub tasks_completed: u64,
    /// ★ CPU 奖励周期池 —— 解题赚取，每次执行时消耗。
    /// 这是 Avida 选择压力的核心机制：
    ///   解题 → 奖励注入 → 更多 CPU 时间 → 更多繁殖机会
    pub bonus_pool: u32,
    /// Which task this organism is currently being tested on.
    pub current_task_index: usize,
    /// Has the current task been solved this check cycle?
    pub task_solved_this_cycle: bool,

    // ── Mutation tracking ─────────────────────────────────────
    /// Number of point mutations applied during this organism's birth.
    pub mutations_at_birth: u64,
}

impl Organism {
    /// Create a new organism with the given genome.
    /// CPU starts fresh, all counters at zero.
    pub fn new(
        id: OrganismId,
        parent_id: OrganismId,
        genome: Vec<Instruction>,
        birth_tick: u64,
        generation: u64,
    ) -> Self {
        Organism {
            id,
            parent_id,
            genome,
            cpu: Cpu::new(),
            birth_tick,
            age_ticks: 0,
            generation,
            alive: true,
            total_instructions_executed: 0,
            divide_count: 0,
            tasks_completed: 0,
            bonus_pool: 0,
            current_task_index: 0,
            task_solved_this_cycle: false,
            mutations_at_birth: 0,
        }
    }

    /// Mark this organism as dead and clear heavy allocations.
    /// The slot can be reused by the object pool.
    #[inline]
    pub fn die(&mut self) {
        self.alive = false;
        // Free genome memory proactively (though pool will replace it).
        self.genome.clear();
        self.genome.shrink_to_fit();
    }

    /// Length of the genome in instructions.
    #[inline]
    pub fn genome_len(&self) -> usize {
        self.genome.len()
    }
}
