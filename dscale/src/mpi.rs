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

//! Distribute a series of simulations across an MPI cluster.
//!
//! Launch your binary with `mpirun -n <N> --hostfile <hosts> ./your_sweep`.
//! The launcher spawns one process per rank across the cluster; each rank
//! reads its rank/size from the environment and runs its own slice of the
//! argument packs. No MPI library linkage is required — only the launcher.
//!
//! ```no_run
//! use dscale::*;
//!
//! let pool_sizes = [3usize, 5, 7, 9];
//! let results = mpi::distribute(pool_sizes, |size| {
//!     let mut sim = SimulationBuilder::new()
//!         // ... build a simulation parameterized by `size` ...
//! #       .add_to_pool::<MyProc>("Nodes", size)
//! #       .within_pool_latency("Nodes", LatencyDistribution::Uniform { low: Jiffies(0), high: Jiffies(1) })
//!         .time_budget(Jiffies(1_000_000))
//!         .build();
//!     sim.run_full_budget().steps()
//! });
//! // `results` holds this rank's outcomes; persist them per rank.
//! # #[derive(Default)] struct MyProc;
//! # impl Process for MyProc {
//! #     fn on_start(&mut self) {}
//! #     fn on_message(&mut self, _: Pid, _: MessagePtr) {}
//! #     fn on_timer(&mut self, _: TimerId) {}
//! # }
//! ```

use std::env;

/// This process's MPI rank (0-based), or `0` when not launched under MPI.
pub fn rank() -> usize {
    world().0
}

/// Total number of MPI ranks, or `1` when not launched under MPI.
pub fn size() -> usize {
    world().1
}

fn world() -> (usize, usize) {
    let read = |keys: &[&str]| keys.iter().find_map(|k| env::var(k).ok()?.parse().ok());
    let rank = read(&["OMPI_COMM_WORLD_RANK", "PMI_RANK", "SLURM_PROCID"]).unwrap_or(0);
    let size = read(&["OMPI_COMM_WORLD_SIZE", "PMI_SIZE", "SLURM_NTASKS"]).unwrap_or(1);
    (rank, size)
}

/// Runs `run` on this rank's slice of `args` and returns those results.
///
/// Argument packs are dealt out round-robin by position, so every pack runs
/// on exactly one rank and the load is balanced across ranks. Each rank gets
/// only its own results; there is no cross-rank gather — write results to a
/// shared filesystem, database, or per-rank file keyed by [`rank`].
pub fn distribute<A, R>(args: impl IntoIterator<Item = A>, run: impl Fn(A) -> R) -> Vec<R> {
    let (rank, size) = world();
    args.into_iter()
        .enumerate()
        .filter(|(i, _)| i % size == rank)
        .map(|(_, a)| run(a))
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn ranks_partition_args_disjointly_and_completely() {
        let total = 100;
        for size in 1..=8 {
            let mut seen: Vec<usize> = (0..size)
                .flat_map(|rank| {
                    (0..total)
                        .enumerate()
                        .filter(move |(i, _)| i % size == rank)
                        .map(|(_, a)| a)
                })
                .collect();
            seen.sort();
            assert_eq!(seen, (0..total).collect::<Vec<_>>(), "size={size}");
        }
    }
}
