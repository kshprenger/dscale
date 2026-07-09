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

use std::collections::{HashMap, HashSet};

use std::cmp::Reverse;
use std::sync::Arc;

use crate::ThreadNumber;
use crate::process::ProcessFactory;
use crate::runners::scalable::Workers;
use crate::services::Services;
use crate::{
    Pid, Process,
    events::{Event, FaultEvent, TimedEvent},
    jiffy::Jiffies,
    network::{BandwidthConfig, Network},
    random::{Distr, Seed},
    runners::{SimulationRunner, core::RunnerCore, scalable::ScalableRunner, seq::SeqRunner},
    sim_flavor::SimulationFlavor,
    topology::{GLOBAL_POOL, LatencyTopology, PoolListing, Topology},
};

/// Builder for configuring and constructing a simulation.
///
/// Use the builder methods to add process pools, set network topology,
/// configure bandwidth, choose an execution mode (single-threaded or parallel),
/// and finally call [`SimulationBuilder::build`] to obtain a runnable simulation.
#[derive(Default)]
pub struct SimulationBuilder {
    seed: Seed,
    time_budget: Jiffies,
    next_pid: usize,
    handles: Vec<Option<ProcessFactory>>,
    pools: HashMap<String, Vec<Pid>>,
    latency_topology: LatencyTopology,
    configured_latency_pool_pairs: HashSet<(String, String)>,
    bandwidth: BandwidthConfig,
    flavor: Option<SimulationFlavor>,
    safe_parallel_window: Jiffies,
    fault_events: Vec<Reverse<TimedEvent>>,
    simulation_name: Option<String>,
    default_latency: Option<Distr>,
}

impl SimulationBuilder {
    pub fn new() -> Self {
        Self {
            safe_parallel_window: Jiffies(usize::MAX),
            ..Default::default()
        }
    }
}

impl SimulationBuilder {
    /// Creates a named pool of `size` processes of type `P`.
    /// Every process is also added to the [`GLOBAL_POOL`].
    pub fn add_pool<P: Process + Default + Send + 'static>(
        mut self,
        name: &str,
        size: usize,
    ) -> SimulationBuilder {
        (0..size).for_each(|_| {
            let id = self.next_pid;
            self.next_pid += 1;
            self.handles.push(Some(Box::new(|| Box::new(P::default()))));
            self.pools.entry(name.to_string()).or_default().push(id);
            self.pools
                .entry(GLOBAL_POOL.to_string())
                .or_default()
                .push(id);
        });

        self
    }

    /// Sets the random seed for deterministic execution.
    pub fn seed(mut self, seed: Seed) -> Self {
        self.seed = seed;
        self
    }

    /// Sets the maximum simulation duration. The simulation stops when this time is reached.
    pub fn time_budget(mut self, time_budget: Jiffies) -> Self {
        self.time_budget = time_budget;
        self
    }

    /// Sets the latency distribution used for any pool pair that has no
    /// explicit distribution configured via [`SimulationBuilder::within_pool_latency`]
    /// or [`SimulationBuilder::between_pool_latency`].
    pub fn default_latency(mut self, distr: Distr) -> Self {
        self.default_latency = Some(distr);
        self
    }

    /// Configures latency between processes within the same named pool.
    pub fn within_pool_latency(mut self, pool: &str, distr: Distr) -> Self {
        self.apply_latency(pool, pool, distr);
        self
    }

    /// Configures latency between processes in two different pools (symmetric).
    pub fn between_pool_latency(mut self, from: &str, to: &str, distr: Distr) -> Self {
        self.apply_latency(from, to, distr);
        self
    }

    fn apply_latency(&mut self, from: &str, to: &str, distr: Distr) {
        let from_vec: Vec<Pid> = self
            .pools
            .get(from)
            .unwrap_or_else(|| panic!("No pool found: {from}"))
            .clone();

        let to_vec: Vec<Pid> = self
            .pools
            .get(to)
            .unwrap_or_else(|| panic!("No pool found: {to}"))
            .clone();

        let cartesian_product = from_vec
            .iter()
            .flat_map(|x| to_vec.iter().map(move |y| (*x, *y)));

        let cartesian_product_backwards = from_vec
            .iter()
            .flat_map(|x| to_vec.iter().map(move |y| (*y, *x)));

        // Ensure matrix is large enough
        let max_pid = from_vec
            .iter()
            .chain(to_vec.iter())
            .copied()
            .max()
            .unwrap_or(0)
            + 1;
        if self.latency_topology.len() < max_pid {
            self.latency_topology
                .resize_with(max_pid, || vec![None; max_pid]);
        }
        for row in &mut self.latency_topology {
            if row.len() < max_pid {
                row.resize(max_pid, None);
            }
        }

        cartesian_product.for_each(|(from, to)| {
            self.latency_topology[from][to] = Some(distr.clone());
        });

        cartesian_product_backwards.for_each(|(from, to)| {
            self.latency_topology[from][to] = Some(distr.clone());
        });

        self.safe_parallel_window = std::cmp::min(self.safe_parallel_window, distr.safe_window());

        let key = if from <= to {
            (from.to_string(), to.to_string())
        } else {
            (to.to_string(), from.to_string())
        };
        self.configured_latency_pool_pairs.insert(key);
    }

    /// Configures per-process NIC bandwidth limits.
    pub fn vnic_bandwidth(mut self, bandwidth: BandwidthConfig) -> Self {
        self.bandwidth = bandwidth;
        self
    }

    /// Selects single-threaded execution mode (default).
    pub fn seq_sched(mut self) -> Self {
        assert!(
            self.flavor.is_none(),
            "Execution mode already set; cannot call both seq_sched() and par_sched()"
        );
        self.flavor = Some(SimulationFlavor::Seq);
        self
    }

    /// Selects parallel execution mode using the given number of worker threads.
    pub fn par_sched(mut self, threads: ThreadNumber) -> Self {
        assert!(
            self.flavor.is_none(),
            "Execution mode already set; cannot call both seq_sched() and par_sched()"
        );
        self.flavor = Some(SimulationFlavor::Par(threads));
        self
    }

    /// Breaks the link between two pids from `start` until `end`.
    pub fn break_link(mut self, start: Jiffies, end: Jiffies, pid1: Pid, pid2: Pid) -> Self {
        debug_assert!(start <= end, "break end should be greater than start");
        self.push_fault(start, FaultEvent::BreakLink { pid1, pid2 });
        self.push_fault(end, FaultEvent::RestoreLink { pid1, pid2 });
        self
    }

    /// Isolates a pid (breaks all its links) from `start` until `end`.
    pub fn isolate(mut self, start: Jiffies, end: Jiffies, pid: Pid) -> Self {
        debug_assert!(start <= end, "isolation end should be greater than start");
        self.push_fault(start, FaultEvent::Isolate { pid });
        self.push_fault(end, FaultEvent::FinishIsolation { pid });
        self
    }

    fn push_fault(&mut self, at: Jiffies, event: FaultEvent) {
        self.fault_events.push(Reverse(TimedEvent {
            invocation_time: at,
            event: Event::Fault(event),
        }));
    }

    /// Gives the simulation instance a name, included in log output.
    pub fn name(mut self, name: &str) -> Self {
        self.simulation_name = Some(name.to_string());
        self
    }

    fn init_logger(simulation_name: Option<String>) {
        let mut builder = env_logger::Builder::from_default_env();

        if let Some(name) = simulation_name {
            builder.format(move |buf, record| {
                use std::io::Write;
                let level = record.level();
                writeln!(
                    buf,
                    "[{} {:>5} {}] [{name}] {}",
                    buf.timestamp(),
                    level,
                    record.target(),
                    record.args()
                )
            });
        }

        let _ = builder.try_init();
    }

    /// Finalizes configuration and builds the simulation runner.
    ///
    /// Panics if a pool pair has no configured latency and no
    /// [`SimulationBuilder::default_latency`] is set.
    pub fn build(mut self) -> Box<dyn SimulationRunner> {
        Self::init_logger(self.simulation_name.clone());

        let mut pool_listing = PoolListing::default();

        // Ensure latency_topology matrix is sized for all processes
        let n = self.next_pid;
        self.latency_topology.resize_with(n, || vec![None; n]);
        for row in &mut self.latency_topology {
            row.resize(n, None);
        }

        // Validate that every pair of non-global pools has latency configured.
        let mut user_pools: Vec<String> = self
            .pools
            .keys()
            .filter(|k| k.as_str() != GLOBAL_POOL)
            .cloned()
            .collect();

        user_pools.sort();

        for i in 0..user_pools.len() {
            for j in i..user_pools.len() {
                let a = &user_pools[i];
                let b = &user_pools[j];

                if !self
                    .configured_latency_pool_pairs
                    .contains(&(a.clone(), b.clone()))
                {
                    if let Some(default_latency_distr) = self.default_latency {
                        self.apply_latency(a, b, default_latency_distr);
                    } else {
                        panic!(
                            "No latency configured for pool pair ({a}, {b}). Either configure it explicitly or set up a default latency distribution."
                        )
                    }
                }
            }
        }

        for (name, ids) in self.pools {
            pool_listing.insert(name, ids);
        }

        let topology = Topology::new_arc(pool_listing.clone(), self.latency_topology);
        let network = Network::new(self.seed, self.bandwidth, topology.clone());
        let factories: Vec<ProcessFactory> = self
            .handles
            .into_iter()
            .map(|opt| opt.expect("uninitialized process slot"))
            .collect();

        let services = Arc::new(Services::new(topology.clone()));

        let mut runner_core = RunnerCore::new(
            services.clone(),
            self.seed,
            network,
            self.time_budget,
            factories.len(),
            topology.clone(),
        );

        runner_core.seed_events(self.fault_events);

        match self.flavor.unwrap_or_default() {
            SimulationFlavor::Seq => {
                let runner = SeqRunner::new(runner_core, factories, self.seed);
                Box::new(runner)
            }
            SimulationFlavor::Par(threads) => {
                let workers = Workers::new(services, factories, threads, self.seed);
                Box::new(ScalableRunner::new(
                    runner_core,
                    workers,
                    self.safe_parallel_window,
                ))
            }
        }
    }
}
