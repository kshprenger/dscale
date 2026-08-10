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

use std::sync::Arc;

use rand::Rng;
use rand_distr::{Bernoulli, Distribution, Normal, Uniform};

use crate::Pid;
use crate::jiffy::Jiffies;
use crate::random::Randomizer;
use crate::topology::Topology;

pub(crate) struct Latency {
    topology: Arc<Topology>,
    randomizer: Randomizer,
}

impl Latency {
    pub(crate) fn new(randomizer: Randomizer, topology: Arc<Topology>) -> Self {
        Self {
            randomizer,
            topology,
        }
    }

    pub(crate) fn random_latency(&mut self, source: Pid, target: Pid) -> Jiffies {
        let distribution = self.topology.get_distribution(source, target);
        self.randomizer.random_jiffies(distribution)
    }
}

/// Probability Distributions used to sample network latencies.
#[derive(Copy, Clone, Debug)]
pub enum LatencyDistribution {
    /// Uniform distribution over `[low, high]`.
    Uniform { low: Jiffies, high: Jiffies },
    /// Bernoulli trial: with probability `p` the latency is the given value, otherwise 0.
    Bernoulli { p: f64, value: Jiffies },
    /// Truncated normal distribution clamped to `[low, high]`.
    /// See <https://en.wikipedia.org/wiki/Truncated_normal_distribution>.
    Normal {
        mean: Jiffies,
        std_dev: Jiffies,
        low: Jiffies,
        high: Jiffies,
    },
    /// Constant distribution: always returns the same value.
    Constant { value: Jiffies },
}

impl LatencyDistribution {
    pub(crate) fn safe(&self) -> Jiffies {
        match self.clone() {
            Self::Uniform { low, .. } => low,
            Self::Bernoulli { .. } => Jiffies(1),
            Self::Normal { low, .. } => low,
            Self::Constant { value } => value,
        }
    }
}

impl Distribution<Jiffies> for LatencyDistribution {
    fn sample<R: Rng + ?Sized>(&self, rng: &mut R) -> Jiffies {
        match *self {
            Self::Uniform { low, high } => {
                let dist = Uniform::new_inclusive(low.0, high.0).expect("valid uniform bounds");
                Jiffies(dist.sample(rng))
            }

            Self::Bernoulli { p, value } => {
                let trial = Bernoulli::new(p).expect("Bernoulli probability must be in 0.0..=1.0");

                if trial.sample(rng) { value } else { Jiffies(0) }
            }

            Self::Normal {
                mean,
                std_dev,
                low,
                high,
            } => {
                let dist = Normal::new(mean.0 as f64, std_dev.0 as f64)
                    .expect("standard deviation must be positive");

                let sampled = dist.sample(rng).round() as usize;
                Jiffies(sampled.clamp(low.0, high.0))
            }

            Self::Constant { value } => value,
        }
    }
}
