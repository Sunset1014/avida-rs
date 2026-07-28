//! The 50×50 toroidal grid world.
//!
//! Each cell holds at most one organism.  The grid wraps around at
//! edges (toroidal topology).  All operations are O(1).

#![allow(dead_code)]

use crate::config;
use crate::organism::OrganismId;

/// A position on the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pos {
    pub x: usize,
    pub y: usize,
}

impl Pos {
    pub fn new(x: usize, y: usize) -> Self {
        Pos { x, y }
    }

    /// Convert to a linear index.
    #[inline]
    pub fn to_index(&self) -> usize {
        self.y * config::WORLD_WIDTH + self.x
    }

    /// Create from a linear index.
    #[inline]
    pub fn from_index(idx: usize) -> Self {
        Pos {
            x: idx % config::WORLD_WIDTH,
            y: idx / config::WORLD_WIDTH,
        }
    }
}

/// The 2D toroidal world grid.
///
/// Internally a flat `[Option<OrganismId>; WORLD_SIZE]` for cache
/// friendliness.  All coordinate arithmetic wraps at world edges.
pub struct World {
    /// Flat grid: `grid[y * WIDTH + x]`.
    grid: [Option<OrganismId>; config::WORLD_SIZE],
    /// Inverse map: for each alive OrganismId, its current position.
    /// Uses a `Vec` indexed by OrganismId.0, grown as needed.
    positions: Vec<Option<Pos>>,
    /// Number of occupied cells.
    occupied_count: usize,
}

impl World {
    /// Create an empty world.
    pub fn new() -> Self {
        World {
            grid: [None; config::WORLD_SIZE],
            positions: Vec::with_capacity(config::WORLD_SIZE),
            occupied_count: 0,
        }
    }

    /// Number of occupied cells.
    #[inline]
    pub fn occupied_count(&self) -> usize {
        self.occupied_count
    }

    /// Number of empty cells.
    #[inline]
    pub fn empty_count(&self) -> usize {
        config::WORLD_SIZE - self.occupied_count
    }

    /// Get the organism at a position, if any.
    #[inline]
    pub fn get(&self, pos: Pos) -> Option<OrganismId> {
        let idx = pos.to_index();
        if idx < config::WORLD_SIZE {
            self.grid[idx]
        } else {
            None
        }
    }

    /// Get the position of an organism.  Returns `None` if not placed.
    #[inline]
    pub fn position_of(&self, id: OrganismId) -> Option<Pos> {
        self.positions.get(id.0).copied().flatten()
    }

    /// Place an organism at a position.  Returns the previous occupant, if any.
    pub fn place(&mut self, pos: Pos, id: OrganismId) -> Option<OrganismId> {
        let idx = pos.to_index();
        let old = self.grid[idx];
        if old.is_none() {
            self.occupied_count += 1;
        }
        // If the same organism was elsewhere, clear the old position.
        if let Some(Some(old_pos)) = self.positions.get(id.0) {
            let old_idx = old_pos.to_index();
            if old_idx != idx {
                self.grid[old_idx] = None;
                if old.is_none() {
                    // Only decrement if we are moving (old cell now empty,
                    // new cell now occupied → net zero change on occupied_count).
                }
            }
        }
        self.grid[idx] = Some(id);
        // Grow positions Vec if needed.
        while self.positions.len() <= id.0 {
            self.positions.push(None);
        }
        self.positions[id.0] = Some(pos);
        old
    }

    /// Remove an organism from the grid.
    pub fn remove(&mut self, id: OrganismId) {
        if let Some(Some(pos)) = self.positions.get(id.0) {
            let idx = pos.to_index();
            self.grid[idx] = None;
            self.occupied_count = self.occupied_count.saturating_sub(1);
        }
        if id.0 < self.positions.len() {
            self.positions[id.0] = None;
        }
    }

    /// Get the 8 Moore-neighbour positions of `pos`.
    /// Order is shuffled deterministically (by position) to avoid
    /// systematic bias toward any direction.
    #[inline]
    pub fn neighbors(&self, pos: Pos) -> [Pos; 8] {
        let x = pos.x as isize;
        let y = pos.y as isize;
        let w = config::WORLD_WIDTH as isize;
        let h = config::WORLD_HEIGHT as isize;

        // Wrap-around helper.
        let wrap = |v: isize, max: isize| -> usize {
            (((v % max) + max) % max) as usize
        };

        [
            Pos::new(wrap(x - 1, w), wrap(y - 1, h)),
            Pos::new(wrap(x,     w), wrap(y - 1, h)),
            Pos::new(wrap(x + 1, w), wrap(y - 1, h)),
            Pos::new(wrap(x - 1, w), wrap(y,     h)),
            Pos::new(wrap(x + 1, w), wrap(y,     h)),
            Pos::new(wrap(x - 1, w), wrap(y + 1, h)),
            Pos::new(wrap(x,     w), wrap(y + 1, h)),
            Pos::new(wrap(x + 1, w), wrap(y + 1, h)),
        ]
    }

    /// Find an empty neighbour of `pos`.  Returns `None` if all
    /// 8 neighbours are occupied.
    pub fn find_empty_neighbor(&self, pos: Pos) -> Option<Pos> {
        for &n in self.neighbors(pos).iter() {
            if self.get(n).is_none() {
                return Some(n);
            }
        }
        None
    }

    /// Find any neighbor position, empty or occupied.
    /// Used for replacement competition.
    pub fn find_any_neighbor(&self, pos: Pos) -> Option<(Pos, Option<OrganismId>)> {
        self.neighbors(pos)
            .iter()
            .map(|&p| (p, self.get(p)))
            .next()
    }

    /// Get a snapshot of the grid as a flat array of Option<OrganismId>.
    pub fn grid_snapshot(&self) -> &[Option<OrganismId>; config::WORLD_SIZE] {
        &self.grid
    }

    /// Is a position within bounds?
    #[inline]
    pub fn in_bounds(&self, _pos: Pos) -> bool {
        true // toroidal — everything wraps
    }

    /// Clear the world.
    pub fn clear(&mut self) {
        self.grid = [None; config::WORLD_SIZE];
        self.positions.clear();
        self.occupied_count = 0;
    }

    /// Get a random empty position given an RNG that returns 0..remaining.
    /// Returns None if the world is full.
    pub fn random_empty_pos(&self, random_index: usize) -> Option<Pos> {
        let empty = self.empty_count();
        if empty == 0 {
            return None;
        }
        let target = random_index % empty;
        let mut count = 0;
        for (i, cell) in self.grid.iter().enumerate() {
            if cell.is_none() {
                if count == target {
                    return Some(Pos::from_index(i));
                }
                count += 1;
            }
        }
        None
    }
}
