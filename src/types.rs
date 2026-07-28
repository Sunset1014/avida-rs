//! Core types for the Avida-rs simulator.
//!
//! The instruction set is the "genetic code" of this digital world.
//! Every organism carries a genome of these instructions executed by
//! its virtual CPU.  The set balances expressiveness with interpreter
//! speed: each instruction does one small, deterministic thing.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};

/// Every instruction the virtual CPU can execute.
///
/// Uses `#[repr(u8)]` so a genome is a compact `Vec<u8>`-sized slice
/// and the interpreter dispatch compiles to a jump table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Instruction {
    // ── NOPs: no-operation, but critical for template matching ──
    /// No-op type A — also a template marker.
    NopA = 0,
    /// No-op type B — complements NopA in template matching.
    NopB = 1,
    /// No-op type C — self-complementary template marker.
    NopC = 2,

    // ── Single-register ops (AX) ───────────────────────────────
    Inc  = 3,   // AX = AX.wrapping_add(1)
    Dec  = 4,   // AX = AX.wrapping_sub(1)
    Not  = 5,   // AX = !AX (bitwise)
    Shl  = 6,   // AX = AX.wrapping_shl(1)
    Shr  = 7,   // AX = AX.wrapping_shr(1)

    // ── Binary ALU ops (AX = AX op BX) ─────────────────────────
    Add  = 8,
    Sub  = 9,
    Mul  = 10,
    Div  = 11,   // if BX == 0, AX ← 0; else AX = AX / BX (wrapping)
    Mod  = 12,   // if BX == 0, AX ← 0; else AX = AX % BX
    Nand = 13,  // AX = !(AX & BX)
    And  = 14,
    Or   = 15,
    Xor  = 16,

    // ── Stack (on AX) ─────────────────────────────────────────
    Push = 17,
    Pop  = 18,

    // ── Register moves ─────────────────────────────────────────
    MovAB = 19,  // BX ← AX
    MovAC = 20,  // CX ← AX
    MovBA = 21,  // AX ← BX
    MovBC = 22,  // CX ← BX
    MovCA = 23,  // AX ← CX
    MovCB = 24,  // BX ← CX
    SwapAB = 25, // AX ↔ BX
    SwapAC = 26, // AX ↔ CX
    SwapBC = 27, // BX ↔ CX

    // ── Load immediate ─────────────────────────────────────────
    /// AX ← next genome word (the following instruction treated as u32).
    /// IP skips the data word.
    LoadImm = 28,

    // ── Conditional jumps (compare AX, BX) ────────────────────
    /// If AX < BX, skip next instruction.
    IfLess = 29,
    /// If AX > BX, skip next instruction.
    IfGreater = 30,
    /// If AX == BX, skip next instruction.
    IfEqual = 31,

    // ── Unconditional jumps ────────────────────────────────────
    /// IP ← IP + AX (mod genome length).  Forward jump.
    Jump = 32,
    /// IP ← IP - AX (mod genome length).  Backward jump.
    JumpBack = 33,

    // ── Head-based genome operations (the key Avida innovation) ─
    /// Search forward from IP for complement of template at read-head.
    /// On match, set flow-head (IP) there.  On miss, advance IP by 1.
    HSearchF = 34,
    /// Search backward from IP for complement of template at read-head.
    HSearchB = 35,
    /// Copy one instruction from read-head to write-head. Advance both.
    HCopy = 36,
    /// Allocate offspring buffer.  Resets write-head to buffer start.
    /// Also primes the internal "allocated" flag so HDivide can fire.
    HAlloc = 37,
    /// Trigger reproduction.  Only succeeds if HAlloc preceded it and
    /// enough genome was copied.  Creates offspring in world.
    HDivide = 38,

    // ── I/O for task interaction ───────────────────────────────
    /// Read task input → AX; write AX → task output buffer; if the
    /// task is solved, bonus cycles are awarded.
    IO = 39,
}

impl Instruction {
    /// Total number of distinct instructions.
    pub const COUNT: usize = 40;

    /// Returns a slice of all instructions (useful for random choice).
    pub fn all() -> &'static [Instruction; Self::COUNT] {
        use Instruction::*;
        &[
            NopA, NopB, NopC,
            Inc, Dec, Not, Shl, Shr,
            Add, Sub, Mul, Div, Mod, Nand, And, Or, Xor,
            Push, Pop,
            MovAB, MovAC, MovBA, MovBC, MovCA, MovCB,
            SwapAB, SwapAC, SwapBC,
            LoadImm,
            IfLess, IfGreater, IfEqual,
            Jump, JumpBack,
            HSearchF, HSearchB, HCopy, HAlloc, HDivide,
            IO,
        ]
    }
}

/// Complement mapping for template matching.
/// NopA ↔ NopB, NopC stays NopC, everything else maps to itself
/// (so only NOP sequences form meaningful templates).
#[inline]
pub fn complement(inst: Instruction) -> Instruction {
    match inst {
        Instruction::NopA => Instruction::NopB,
        Instruction::NopB => Instruction::NopA,
        _ => inst,
    }
}

/// Returns true if the instruction is a NOP variant (template marker).
#[inline]
pub fn is_nop(inst: Instruction) -> bool {
    matches!(inst, Instruction::NopA | Instruction::NopB | Instruction::NopC)
}

/// The current task an organism is attempting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicTask {
    Not,
    Nand,
    And,
    OrNot,
    Or,
    AndNot,
    Nor,
    Xor,
    Equals,
}

impl LogicTask {
    pub const COUNT: usize = 9;

    pub fn all() -> &'static [LogicTask; Self::COUNT] {
        use LogicTask::*;
        &[Not, Nand, And, OrNot, Or, AndNot, Nor, Xor, Equals]
    }

    /// Compute the expected output for the given 32-bit inputs.
    pub fn evaluate(&self, a: u32, b: u32) -> u32 {
        match self {
            LogicTask::Not    => !a,
            LogicTask::Nand   => !(a & b),
            LogicTask::And    => a & b,
            LogicTask::OrNot  => a | !b,
            LogicTask::Or     => a | b,
            LogicTask::AndNot => a & !b,
            LogicTask::Nor    => !(a | b),
            LogicTask::Xor    => a ^ b,
            LogicTask::Equals => if a == b { 1 } else { 0 },
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            LogicTask::Not    => "NOT",
            LogicTask::Nand   => "NAND",
            LogicTask::And    => "AND",
            LogicTask::OrNot  => "ORN",
            LogicTask::Or     => "OR",
            LogicTask::AndNot => "ANDN",
            LogicTask::Nor    => "NOR",
            LogicTask::Xor    => "XOR",
            LogicTask::Equals => "EQU",
        }
    }
}
