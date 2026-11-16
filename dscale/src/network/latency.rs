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
use rand::distr::{Bernoulli, BernoulliError, Distribution, Uniform, uniform};
use rand_distr::{Normal, NormalError};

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

    #[inline(always)]
    pub(crate) fn random_latency(&mut self, source: Pid, target: Pid) -> Jiffies {
        let distribution = self.topology.get_distribution(source, target);
        self.randomizer.random_jiffies(distribution)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum PreparedLatency {
    Uniform(Result<Uniform<usize>, uniform::Error>),
    Bernoulli {
        trial: Result<Bernoulli, BernoulliError>,
        value: Jiffies,
    },
    Normal {
        distribution: Result<Normal<f64>, NormalError>,
        low: Jiffies,
        high: Jiffies,
    },
    Constant(Jiffies),
}

impl PreparedLatency {
    pub(crate) fn new(distribution: LatencyDistribution) -> Self {
        match distribution {
            LatencyDistribution::Uniform { low, high } => {
                Self::Uniform(Uniform::new_inclusive(low.0, high.0))
            }
            LatencyDistribution::Bernoulli { p, value } => Self::Bernoulli {
                trial: Bernoulli::new(p),
                value,
            },
            LatencyDistribution::Normal {
                mean,
                std_dev,
                low,
                high,
            } => Self::Normal {
                distribution: Normal::new(mean.0 as f64, std_dev.0 as f64),
                low,
                high,
            },
            LatencyDistribution::Constant { value } => Self::Constant(value),
        }
    }
}

impl Distribution<Jiffies> for PreparedLatency {
    #[inline(always)]
    fn sample<R: Rng + ?Sized>(&self, rng: &mut R) -> Jiffies {
        match self {
            Self::Uniform(distribution) => Jiffies(
                distribution
                    .as_ref()
                    .expect("valid uniform bounds")
                    .sample(rng),
            ),
            Self::Bernoulli { trial, value } => {
                let trial = trial
                    .as_ref()
                    .expect("Bernoulli probability must be in 0.0..=1.0");
                if trial.sample(rng) {
                    *value
                } else {
                    Jiffies(0)
                }
            }
            Self::Normal {
                distribution,
                low,
                high,
            } => {
                let distribution = distribution
                    .as_ref()
                    .expect("standard deviation must be positive");
                let sampled = distribution.sample(rng).round() as usize;
                Jiffies(sampled.clamp(low.0, high.0))
            }
            Self::Constant(value) => *value,
        }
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
            Self::Bernoulli { .. } => Jiffies(0),
            Self::Normal { low, .. } => low,
            Self::Constant { value } => value,
        }
    }
}

impl Distribution<Jiffies> for LatencyDistribution {
    #[inline]
    fn sample<R: Rng + ?Sized>(&self, rng: &mut R) -> Jiffies {
        PreparedLatency::new(*self).sample(rng)
    }
}
