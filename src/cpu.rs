//! Virtual CPU for each digital organism.
//!
//! Every organism owns an isolated CPU instance.  The CPU:
//! - Holds registers, stack, and three "heads" into the genome
//! - Executes instructions one at a time (called by the scheduler)
//! - Signals reproduction events back to the caller
//!
//! # Performance notes
//! The `step` function is the single hottest path in the simulator.
//! It is deliberately a single `match` over the instruction — the
//! compiler lowers this to a jump table.  Every operation is inline
//! and uses wrapping arithmetic to avoid panics.

#![allow(dead_code)]

use crate::config;
use crate::types::{complement, is_nop, Instruction};

/// Events the CPU can signal back to the evolution loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CpuEvent {
    /// Nothing special happened this tick.
    None,
    /// HDivide executed successfully; offspring genome is ready.
    /// The attached `Vec<Instruction>` is the copied + mutated genome.
    Divide(Vec<Instruction>),
    /// Job done: an IO instruction completed a task.
    TaskCompleted,
}

/// The virtual CPU state for one organism.
///
/// All fields are `pub` so the hot-path interpreter can access them
/// without method-call overhead.  This struct is small enough to stay
/// in L1 cache.
pub struct Cpu {
    // ── General-purpose registers ──────────────────────────────
    pub ax: u32,
    pub bx: u32,
    pub cx: u32,

    // ── Heads (indices into the genome Vec) ────────────────────
    /// Instruction pointer — which instruction executes next.
    pub ip: usize,
    /// Read head — where HCopy reads from.
    pub read_head: usize,
    /// Write head — where HCopy writes to (in offspring buffer).
    pub write_head: usize,
    /// Flow head — used by HSearch as the search origin.
    /// In classic Avida this is separate from IP; we keep them synced
    /// except during search.
    pub flow_head: usize,

    // ── Stack ──────────────────────────────────────────────────
    pub stack: [u32; config::CPU_STACK_SIZE],
    pub stack_ptr: usize,

    // ── Offspring buffer ───────────────────────────────────────
    /// Instructions copied since HAlloc.
    pub offspring: Vec<Instruction>,
    /// Has HAlloc been called in this reproduction cycle?
    pub allocated: bool,

    // ── Task I/O ───────────────────────────────────────────────
    /// Input values provided by the task system (two slots).
    pub task_input: [u32; 2],
    /// Current input index being read.
    pub task_input_idx: usize,
    /// Output buffer (one slot — written by IO).
    pub task_output: u32,
    pub task_output_written: bool,

    // ── Misc ───────────────────────────────────────────────────
    /// General-purpose flag (reserved for future conditional logic).
    #[allow(dead_code)]
    pub flag: bool,
}

impl Cpu {
    /// Create a fresh CPU with all state zeroed.
    pub fn new() -> Self {
        Cpu {
            ax: 0,
            bx: 0,
            cx: 0,
            ip: 0,
            read_head: 0,
            write_head: 0,
            flow_head: 0,
            stack: [0u32; config::CPU_STACK_SIZE],
            stack_ptr: 0,
            offspring: Vec::with_capacity(config::OFFSPRING_BUFFER_SIZE),
            allocated: false,
            task_input: [0, 0],
            task_input_idx: 0,
            task_output: 0,
            task_output_written: false,
            flag: false,
        }
    }

    /// Reset the CPU for a new organism (e.g., offspring).
    /// Preserves the `offspring` Vec allocation for reuse.
    pub fn reset(&mut self) {
        self.ax = 0;
        self.bx = 0;
        self.cx = 0;
        self.ip = 0;
        self.read_head = 0;
        self.write_head = 0;
        self.flow_head = 0;
        self.stack = [0u32; config::CPU_STACK_SIZE];
        self.stack_ptr = 0;
        self.offspring.clear();
        self.allocated = false;
        self.task_input = [0, 0];
        self.task_input_idx = 0;
        self.task_output = 0;
        self.task_output_written = false;
        self.flag = false;
    }

    /// Set task inputs for the next evaluation round.
    #[inline]
    pub fn set_task_inputs(&mut self, a: u32, b: u32) {
        self.task_input = [a, b];
        self.task_input_idx = 0;
        self.task_output = 0;
        self.task_output_written = false;
    }
}

/// Normalise an index into `[0, genome_len)`.
#[inline(always)]
fn mod_index(idx: usize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    idx % len
}

/// Execute one instruction for the given genome.
///
/// Returns a `CpuEvent` if something globally significant happened
/// (divide, task completion).  Otherwise `CpuEvent::None`.
///
/// # Safety / panics
/// This function assumes `genome` is non-empty.  The scheduler must
/// guarantee this before calling.
#[inline]
pub fn step(cpu: &mut Cpu, genome: &[Instruction]) -> CpuEvent {
    let g_len = genome.len();
    if g_len == 0 {
        return CpuEvent::None;
    }

    // Fetch instruction at IP (wrap around)
    let ip = mod_index(cpu.ip, g_len);
    let inst = genome[ip];

    // Advance IP by 1 (most instructions; some override this)
    cpu.ip = ip.wrapping_add(1);

    match inst {
        // ── NOPs ─────────────────────────────────────────────
        Instruction::NopA | Instruction::NopB | Instruction::NopC => {
            // Just cycle — NOPs are template markers consumed by HSearch.
        }

        // ── Single-register ──────────────────────────────────
        Instruction::Inc  => { cpu.ax = cpu.ax.wrapping_add(1); }
        Instruction::Dec  => { cpu.ax = cpu.ax.wrapping_sub(1); }
        Instruction::Not  => { cpu.ax = !cpu.ax; }
        Instruction::Shl  => { cpu.ax = cpu.ax.wrapping_shl(1); }
        Instruction::Shr  => { cpu.ax = cpu.ax.wrapping_shr(1); }

        // ── Binary ALU (AX = AX op BX) ───────────────────────
        Instruction::Add  => { cpu.ax = cpu.ax.wrapping_add(cpu.bx); }
        Instruction::Sub  => { cpu.ax = cpu.ax.wrapping_sub(cpu.bx); }
        Instruction::Mul  => { cpu.ax = cpu.ax.wrapping_mul(cpu.bx); }
        Instruction::Div  => {
            cpu.ax = if cpu.bx != 0 {
                cpu.ax.wrapping_div(cpu.bx)
            } else { 0 };
        }
        Instruction::Mod  => {
            cpu.ax = if cpu.bx != 0 {
                cpu.ax.wrapping_rem(cpu.bx)
            } else { 0 };
        }
        Instruction::Nand => { cpu.ax = !(cpu.ax & cpu.bx); }
        Instruction::And  => { cpu.ax &= cpu.bx; }
        Instruction::Or   => { cpu.ax |= cpu.bx; }
        Instruction::Xor  => { cpu.ax ^= cpu.bx; }

        // ── Stack ───────────────────────────────────────────
        Instruction::Push => {
            if cpu.stack_ptr < config::CPU_STACK_SIZE {
                cpu.stack[cpu.stack_ptr] = cpu.ax;
                cpu.stack_ptr += 1;
            }
        }
        Instruction::Pop => {
            if cpu.stack_ptr > 0 {
                cpu.stack_ptr -= 1;
                cpu.ax = cpu.stack[cpu.stack_ptr];
            }
        }

        // ── Register moves ──────────────────────────────────
        Instruction::MovAB => { cpu.bx = cpu.ax; }
        Instruction::MovAC => { cpu.cx = cpu.ax; }
        Instruction::MovBA => { cpu.ax = cpu.bx; }
        Instruction::MovBC => { cpu.cx = cpu.bx; }
        Instruction::MovCA => { cpu.ax = cpu.cx; }
        Instruction::MovCB => { cpu.bx = cpu.cx; }
        Instruction::SwapAB => { core::mem::swap(&mut cpu.ax, &mut cpu.bx); }
        Instruction::SwapAC => { core::mem::swap(&mut cpu.ax, &mut cpu.cx); }
        Instruction::SwapBC => { core::mem::swap(&mut cpu.bx, &mut cpu.cx); }

        // ── Load immediate ──────────────────────────────────
        Instruction::LoadImm => {
            // Next genome word IS the value.
            let val_ip = mod_index(cpu.ip, g_len);
            cpu.ax = genome[val_ip] as u32;
            cpu.ip = val_ip.wrapping_add(1); // skip the data word
        }

        // ── Conditional skips ───────────────────────────────
        Instruction::IfLess => {
            if cpu.ax < cpu.bx {
                cpu.ip = cpu.ip.wrapping_add(1); // skip next
            }
        }
        Instruction::IfGreater => {
            if cpu.ax > cpu.bx {
                cpu.ip = cpu.ip.wrapping_add(1);
            }
        }
        Instruction::IfEqual => {
            if cpu.ax == cpu.bx {
                cpu.ip = cpu.ip.wrapping_add(1);
            }
        }

        // ── Unconditional jumps ─────────────────────────────
        Instruction::Jump => {
            cpu.ip = cpu.ip.wrapping_add(cpu.ax as usize);
        }
        Instruction::JumpBack => {
            cpu.ip = cpu.ip.wrapping_sub(cpu.ax as usize);
        }

        // ── Head operations ─────────────────────────────────
        Instruction::HSearchF => {
            hsearch(cpu, genome, g_len, true);
        }
        Instruction::HSearchB => {
            hsearch(cpu, genome, g_len, false);
        }
        Instruction::HCopy => {
            // Copy one instruction from read-head to write-head position
            // in the offspring buffer.
            let src_idx = mod_index(cpu.read_head, g_len);
            if cpu.write_head < config::OFFSPRING_BUFFER_SIZE {
                if cpu.write_head >= cpu.offspring.len() {
                    cpu.offspring.push(genome[src_idx]);
                } else {
                    cpu.offspring[cpu.write_head] = genome[src_idx];
                }
            }
            cpu.read_head = cpu.read_head.wrapping_add(1);
            cpu.write_head = cpu.write_head.wrapping_add(1);
        }
        Instruction::HAlloc => {
            cpu.offspring.clear();
            cpu.write_head = 0;
            cpu.allocated = true;
        }
        Instruction::HDivide => {
            if cpu.allocated && !cpu.offspring.is_empty() {
                // Require at least MIN_COPY_FRACTION of parent genome
                // (or at least MIN_GENOME_LENGTH instructions) was copied.
                let min_len = (g_len as f64 * config::MIN_COPY_FRACTION) as usize;
                let min_len = min_len.min(config::MIN_GENOME_LENGTH);
                if cpu.offspring.len() >= min_len {
                    cpu.allocated = false;
                    let child_genome = core::mem::take(&mut cpu.offspring);
                    return CpuEvent::Divide(child_genome);
                }
            }
        }

        // ── I/O for tasks ───────────────────────────────────
        Instruction::IO => {
            // Read one input into AX, then write AX as output.
            if cpu.task_input_idx < 2 {
                cpu.ax = cpu.task_input[cpu.task_input_idx];
                cpu.task_input_idx += 1;
            } else {
                // All inputs read — write AX to output and signal.
                cpu.task_output = cpu.ax;
                cpu.task_output_written = true;
                return CpuEvent::TaskCompleted;
            }
        }
    }

    CpuEvent::None
}

/// Template-based head search.
///
/// Starting from `cpu.flow_head`, search `forward` (or backward) for
/// the complement of the NOP-template that begins at `cpu.read_head`.
/// If found, set `cpu.flow_head` to the match position and
/// `cpu.read_head` to the position after the matched template.
/// If not found, IP advances by 1 (already done) — this is
/// effectively "execute next instruction".
fn hsearch(cpu: &mut Cpu, genome: &[Instruction], g_len: usize, forward: bool) {
    // 1. Read the template starting at read_head: a contiguous run of NOPs.
    let mut templ: [u8; 8] = [0; 8]; // tiny fixed buffer; templates rarely > 8
    let mut t_len = 0;
    let mut idx = mod_index(cpu.read_head, g_len);
    for _ in 0..8 {
        if t_len >= 8 {
            break;
        }
        let inst = genome[mod_index(idx, g_len)];
        if is_nop(inst) {
            templ[t_len] = complement(inst) as u8;
            t_len += 1;
            idx = idx.wrapping_add(1);
        } else {
            break;
        }
    }
    if t_len == 0 {
        return; // no template → no-op
    }

    // 2. Search from flow_head for the complement template.
    let start = mod_index(if forward {
        cpu.flow_head.wrapping_add(1)
    } else {
        cpu.flow_head.wrapping_sub(1)
    }, g_len);

    let mut pos = start;
    for _step in 0..g_len {
        // Try to match the template at `pos`.
        let mut matched = true;
        for j in 0..t_len {
            let genome_inst = genome[mod_index(pos.wrapping_add(j), g_len)];
            if genome_inst as u8 != templ[j] {
                matched = false;
                break;
            }
        }
        if matched {
            // Found! Set flow_head to the match point.
            cpu.flow_head = mod_index(pos, g_len);
            // Advance read_head past the template that was read.
            cpu.read_head = cpu.read_head.wrapping_add(t_len);
            // Also set IP to the instruction right after the matched template.
            cpu.ip = mod_index(pos.wrapping_add(t_len), g_len);
            return;
        }
        if forward {
            pos = pos.wrapping_add(1);
        } else {
            pos = pos.wrapping_sub(1);
        }
        pos = mod_index(pos, g_len);
    }

    // Not found — IP already advanced by 1 (caller did this).
    // Move flow_head one step so repeated searches don't stall.
    if forward {
        cpu.flow_head = cpu.flow_head.wrapping_add(1);
    } else {
        cpu.flow_head = cpu.flow_head.wrapping_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_alu_ops() {
        let mut cpu = Cpu::new();
        let genome = vec![Instruction::Inc, Instruction::Inc, Instruction::Inc];
        step(&mut cpu, &genome);
        step(&mut cpu, &genome);
        step(&mut cpu, &genome);
        assert_eq!(cpu.ax, 3);
    }

    #[test]
    fn test_push_pop() {
        let mut cpu = Cpu::new();
        cpu.ax = 42;
        let genome = vec![Instruction::Push, Instruction::Inc, Instruction::Pop];
        step(&mut cpu, &genome); // push 42
        assert_eq!(cpu.stack_ptr, 1);
        step(&mut cpu, &genome); // ax = 43
        step(&mut cpu, &genome); // pop → ax = 42
        assert_eq!(cpu.ax, 42);
    }

    #[test]
    fn test_divide_requires_alloc() {
        let mut cpu = Cpu::new();
        let genome = vec![Instruction::HDivide; 10];
        // No HAlloc first — divide should be ignored.
        let ev = step(&mut cpu, &genome);
        assert_eq!(ev, CpuEvent::None);
    }

    #[test]
    fn test_divide_with_copy() {
        let mut cpu = Cpu::new();
        // Genome: HAlloc, then HCopy instructions, then HDivide.
        let mut genome = vec![Instruction::HAlloc];
        // Position read_head past the HAlloc so copies start from the HCopy block.
        cpu.read_head = 1;
        for _ in 0..50 {
            genome.push(Instruction::HCopy);
        }
        genome.push(Instruction::HDivide);

        // Execute all instructions until divide fires.
        let mut result = CpuEvent::None;
        for _ in 0..genome.len() {
            let ev = step(&mut cpu, &genome);
            if ev != CpuEvent::None {
                result = ev;
                break;
            }
        }
        match result {
            CpuEvent::Divide(child) => {
                assert!(!child.is_empty());
                assert!(child.iter().all(|&i| i == Instruction::HCopy),
                    "Child genome should contain only HCopy, got: {:?}", child);
            }
            _ => panic!("Expected Divide event, got {:?}", result),
        }
    }

    #[test]
    fn test_load_imm() {
        let mut cpu = Cpu::new();
        let genome = vec![Instruction::LoadImm, Instruction::NopC /* = 2 */, Instruction::NopA];
        step(&mut cpu, &genome); // LoadImm
        assert_eq!(cpu.ax, 2);
        assert_eq!(cpu.ip, 2); // skipped the data word
    }

    #[test]
    fn test_conditional_skip() {
        let mut cpu = Cpu::new();
        cpu.ax = 5;
        cpu.bx = 5;
        let genome = vec![Instruction::IfEqual, Instruction::Inc, Instruction::Inc];
        // IfEqual skips the first Inc if AX == BX
        step(&mut cpu, &genome); // IfEqual: skip next
        assert_eq!(cpu.ip, 2); // jumped to index 2
        step(&mut cpu, &genome); // Inc at index 2
        assert_eq!(cpu.ax, 6);
    }
}
