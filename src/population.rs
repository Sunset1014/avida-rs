//! Population object pool.
//!
//! Organisms are stored in a pre-allocated `Vec` and referenced by
//! `OrganismId`.  Dead organisms have their slots returned to a free
//! list, so we avoid repeated heap allocations during the birth/death
//! cycle.  The pool can grow if needed, but the initial capacity is
//! sized to accommodate the maximum possible population (every cell
//! occupied = 2500).  In practice the population stabilises well below
//! that, so the initial allocation is the final allocation.

#![allow(dead_code)]

use crate::organism::{Organism, OrganismId};

/// A pool of organisms with O(1) allocate/deallocate.
pub struct Population {
    /// All organism slots.  `alive == false` means the slot is free.
    organisms: Vec<Organism>,
    /// Indices of free slots for reuse.
    free_list: Vec<usize>,
    /// Number of currently alive organisms.
    alive_count: usize,
    /// Total organisms ever born (for stats).
    pub total_born: u64,
    /// Total organisms ever died (for stats).
    pub total_died: u64,
}

impl Population {
    /// Create a population pool with the given initial capacity.
    pub fn with_capacity(capacity: usize) -> Self {
        Population {
            organisms: Vec::with_capacity(capacity),
            free_list: Vec::with_capacity(capacity / 4),
            alive_count: 0,
            total_born: 0,
            total_died: 0,
        }
    }

    /// Number of alive organisms.
    #[inline]
    pub fn alive_count(&self) -> usize {
        self.alive_count
    }

    /// Total slots allocated (alive + dead).
    #[inline]
    pub fn total_slots(&self) -> usize {
        self.organisms.len()
    }

    /// Insert a new organism.  Returns its ID.
    /// Prefers reusing a dead slot; otherwise pushes to the end.
    pub fn insert(&mut self, organism: Organism) -> OrganismId {
        self.total_born += 1;
        if let Some(free_idx) = self.free_list.pop() {
            // Reuse dead slot.
            self.organisms[free_idx] = organism;
            self.alive_count += 1;
            OrganismId(free_idx)
        } else {
            // Allocate new slot.
            let id = OrganismId(self.organisms.len());
            self.organisms.push(organism);
            self.alive_count += 1;
            id
        }
    }

    /// Get a reference to an organism by ID.
    /// Returns `None` if the ID is invalid or the organism is dead.
    #[inline]
    pub fn get(&self, id: OrganismId) -> Option<&Organism> {
        self.organisms.get(id.0).filter(|o| o.alive)
    }

    /// Get a mutable reference to an organism by ID.
    #[inline]
    pub fn get_mut(&mut self, id: OrganismId) -> Option<&mut Organism> {
        self.organisms.get_mut(id.0).filter(|o| o.alive)
    }

    /// Kill an organism and return its slot to the free list.
    pub fn kill(&mut self, id: OrganismId) {
        if let Some(org) = self.organisms.get_mut(id.0) {
            if org.alive {
                org.die();
                self.free_list.push(id.0);
                self.alive_count = self.alive_count.saturating_sub(1);
                self.total_died += 1;
            }
        }
    }

    /// Iterate over all alive organisms (immutable).
    pub fn iter_alive(&self) -> impl Iterator<Item = &Organism> {
        self.organisms.iter().filter(|o| o.alive)
    }

    /// Iterate over all alive organisms (mutable).
    pub fn iter_alive_mut(&mut self) -> impl Iterator<Item = &mut Organism> {
        self.organisms.iter_mut().filter(|o| o.alive)
    }

    /// Iterate over (OrganismId, &Organism) for all alive organisms.
    pub fn iter_alive_with_id(&self) -> impl Iterator<Item = (OrganismId, &Organism)> {
        self.organisms
            .iter()
            .enumerate()
            .filter(|(_, o)| o.alive)
            .map(|(i, o)| (OrganismId(i), o))
    }

    /// Iterate over (OrganismId, &mut Organism) for all alive organisms.
    pub fn iter_alive_mut_with_id(&mut self) -> impl Iterator<Item = (OrganismId, &mut Organism)> {
        self.organisms
            .iter_mut()
            .enumerate()
            .filter(|(_, o)| o.alive)
            .map(|(i, o)| (OrganismId(i), o))
    }

    /// Get a snapshot of all alive organism IDs (for the world grid).
    pub fn alive_ids(&self) -> Vec<OrganismId> {
        self.organisms
            .iter()
            .enumerate()
            .filter(|(_, o)| o.alive)
            .map(|(i, _)| OrganismId(i))
            .collect()
    }

    /// Kill organisms that haven't been active in `max_age` ticks.
    /// Returns the number killed.
    pub fn cull_old(&mut self, current_tick: u64, max_age: u64) -> usize {
        let mut to_kill = Vec::new();
        for (i, org) in self.organisms.iter().enumerate() {
            if org.alive && current_tick.saturating_sub(org.birth_tick) > max_age {
                // Don't cull if they've reproduced successfully.
                if org.divide_count == 0 {
                    to_kill.push(OrganismId(i));
                }
            }
        }
        let count = to_kill.len();
        for id in to_kill {
            self.kill(id);
        }
        count
    }
}
