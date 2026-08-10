// DScale: deterministic distributed systems simulator
// Copyright (C) 2026  Konstantin Shprenger

// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.

// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

use rand::{RngExt, SeedableRng, rngs::SmallRng, seq::IndexedRandom};
use rand_distr::Distribution;

use crate::Jiffies;

/// Represents seed type for deterministic random number generators.
pub type Seed = u64;

#[derive(Debug)]
pub(crate) struct Randomizer {
    rnd: SmallRng,
}

impl Default for Randomizer {
    fn default() -> Self {
        Self {
            rnd: SmallRng::seed_from_u64(0),
        }
    }
}

impl Randomizer {
    pub(crate) fn new(seed: Seed) -> Self {
        Self {
            rnd: SmallRng::seed_from_u64(seed),
        }
    }

    pub(crate) fn random_jiffies(&mut self, d: impl Distribution<Jiffies>) -> Jiffies {
        self.rnd.sample(d)
    }

    pub(crate) fn choose_from_slice<'a, T: Copy>(&mut self, from: &[T]) -> T {
        from.choose(&mut self.rnd)
            .copied()
            .expect("choose from empty slice")
    }
}
