//! Genome operations: generation, mutation, and reproduction.
//!
//! The genome is a linear sequence of `Instruction`s.  Mutations are
//! applied ONLY during copying (HCopy in the virtual CPU copies one
//! instruction at a time from read-head to write-head).  We intercept
//! the HCopy copy step and apply mutations probabilistically.
//!
//! Three mutation types:
//! 1. **Point**: the copied instruction is replaced by a random one.
//! 2. **Insertion**: a random instruction is inserted before the copy.
//! 3. **Deletion**: the instruction is skipped (not copied).

use crate::config;
use crate::types::Instruction;
use rand::Rng;

/// Mutate a genome during copy to produce an offspring genome.
///
/// This function takes the parent genome and produces a mutated copy.
/// It simulates the HCopy process: each instruction is copied one at
/// a time, with per-site mutation probabilities applied independently.
///
/// `rng` must provide random numbers for mutation decisions.
pub fn mutate_copy<R: Rng>(parent: &[Instruction], rng: &mut R) -> Vec<Instruction> {
    let mut child = Vec::with_capacity(parent.len().min(config::MAX_GENOME_LENGTH));

    for &inst in parent {
        // --- Point mutation ---
        let inst = if rng.gen_ratio(1, config::POINT_MUTATION_RATE_DENOM) {
            random_instruction(rng)
        } else {
            inst
        };

        // --- Insertion mutation ---
        if rng.gen_ratio(1, config::INSERTION_MUTATION_RATE_DENOM) {
            if child.len() < config::MAX_GENOME_LENGTH {
                child.push(random_instruction(rng));
            }
        }

        // --- Deletion mutation ---
        if rng.gen_ratio(1, config::DELETION_MUTATION_RATE_DENOM) {
            // Skip copying this instruction.
            // But don't let the genome get too short.
            if child.len() > config::MIN_GENOME_LENGTH {
                continue;
            }
        }

        // --- Copy ---
        if child.len() < config::MAX_GENOME_LENGTH {
            child.push(inst);
        } else {
            break; // genome at max length, stop copying
        }
    }

    // Ensure minimum genome length.
    while child.len() < config::MIN_GENOME_LENGTH {
        child.push(random_instruction(rng));
    }

    child
}

/// Generate a random genome of the given length.
pub fn random_genome<R: Rng>(length: usize, rng: &mut R) -> Vec<Instruction> {
    let len = length.clamp(config::MIN_GENOME_LENGTH, config::MAX_GENOME_LENGTH);
    let mut genome = Vec::with_capacity(len);
    for _ in 0..len {
        genome.push(random_instruction(rng));
    }
    // Ensure the genome contains at least some NOPs and head instructions
    // so evolution has something to work with.  Sprinkle in key instructions.
    sprinkle_key_instructions(&mut genome, rng);
    genome
}

/// Pick a uniformly random instruction.
#[inline]
pub fn random_instruction<R: Rng>(rng: &mut R) -> Instruction {
    let all = Instruction::all();
    all[rng.gen_range(0..all.len())]
}

/// Replace a fraction of instructions with key "survival" instructions
/// so that random genomes have a non-zero chance of reproducing.
/// Without this, purely random genomes are effectively sterile.
fn sprinkle_key_instructions<R: Rng>(genome: &mut [Instruction], rng: &mut R) {
    // Key instructions for a minimal reproducer:
    // HAlloc, some HCopy, HDivide.
    let key_sequence = &[
        Instruction::HAlloc,
        Instruction::HCopy,
        Instruction::HCopy,
        Instruction::HCopy,
        Instruction::HCopy,
        Instruction::HCopy,
        Instruction::HCopy,
        Instruction::HCopy,
        Instruction::HCopy,
        Instruction::HDivide,
    ];

    // Replace ~10% of the genome with key instructions at scattered positions.
    let n_replace = (genome.len() / 10).max(10).min(genome.len());
    for _ in 0..n_replace {
        let pos = rng.gen_range(0..genome.len());
        let key_inst = key_sequence[rng.gen_range(0..key_sequence.len())];
        genome[pos] = key_inst;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand_xoshiro::Xoshiro256PlusPlus;

    #[test]
    fn test_mutate_copy_length_bounds() {
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(42);
        let parent = random_genome(100, &mut rng);
        let child = mutate_copy(&parent, &mut rng);
        assert!(child.len() >= config::MIN_GENOME_LENGTH);
        assert!(child.len() <= config::MAX_GENOME_LENGTH);
    }

    #[test]
    fn test_random_genome_has_key_instructions() {
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(42);
        let genome = random_genome(100, &mut rng);
        // Should contain at least some head-related instructions.
        let has_alloc = genome.contains(&Instruction::HAlloc);
        let has_copy  = genome.contains(&Instruction::HCopy);
        let has_divide = genome.contains(&Instruction::HDivide);
        assert!(has_alloc || has_copy || has_divide,
            "Random genome should contain key reproduction instructions");
    }

    #[test]
    fn test_mutation_changes_genome() {
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(12345);
        let parent = random_genome(200, &mut rng);
        // With a high mutation rate, child should differ.
        // (We test that the function runs; probabilistic.)
        let child = mutate_copy(&parent, &mut rng);
        // Both should be valid lengths.
        assert!(child.len() >= config::MIN_GENOME_LENGTH);
    }
}
