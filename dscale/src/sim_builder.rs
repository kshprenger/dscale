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

use std::cmp::Reverse;
use std::future::Future;
use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::process::ProcessFactory;
use crate::runners::scalable::Workers;
use crate::services::Services;
use crate::topology::{Pool, PoolPairToLatency, PoolPtr, PoolToBandwidth};
use crate::{LatencyDistribution, ThreadNumber};
use crate::{
    Pid, Process, ProcessContext,
    events::{Event, FaultEvent, TimedEvent},
    jiffy::Jiffies,
    network::{BandwidthConfig, Network},
    random::Seed,
    runners::{Runner, core::RunnerCore, scalable::ScalableRunner, seq::SeqRunner},
    topology::{GLOBAL_POOL, Topology},
};

/// Builder for configuring and constructing a simulation.
///
/// Use the builder methods to add process pools, set network topology,
/// configure bandwidth, choose an execution mode (single-threaded or parallel),
/// and finally call [`SimulationBuilder::build`] to obtain a runnable simulation.
pub struct SimulationBuilder {
    seed: Seed,
    time_budget: Jiffies,
    next_pid: usize,
    handles: Vec<Option<ProcessFactory>>,
    next_pool_id: usize,
    pool_name_to_ptr: FxHashMap<String, PoolPtr>,
    pools: FxHashMap<PoolPtr, Vec<Pid>>,
    pool_pair_to_latency: PoolPairToLatency,
    pool_to_bandwidth: PoolToBandwidth,
    threads: Option<ThreadNumber>,
    safe_parallel_window: Jiffies,
    fault_events: Vec<Reverse<TimedEvent>>,
    simulation_name: Option<String>,
    default_latency: Option<LatencyDistribution>,
    default_bandwidth: BandwidthConfig,
    jiffies_per_second: usize,
}

impl SimulationBuilder {
    pub fn new() -> Self {
        Self {
            seed: Seed::default(),
            time_budget: Jiffies::default(),
            next_pid: 0,
            handles: Vec::new(),
            next_pool_id: 0,
            pool_name_to_ptr: FxHashMap::default(),
            pools: FxHashMap::default(),
            pool_pair_to_latency: PoolPairToLatency::default(),
            pool_to_bandwidth: PoolToBandwidth::default(),
            threads: None,
            safe_parallel_window: Jiffies(usize::MAX),
            fault_events: Vec::new(),
            simulation_name: None,
            default_latency: None,
            default_bandwidth: BandwidthConfig::default(),
            jiffies_per_second: 1000,
        }
    }
}

impl SimulationBuilder {
    /// Creates a named pool of `size` processes of type `P`.
    /// Every process is also added to the [`GLOBAL_POOL`].
    /// If pool already exist, it adds the processes to this pool.
    pub fn add_to_pool<P: Process + Default>(self, name: &str, size: usize) -> Self {
        self.add_factories(name, size, || {
            Box::new(|ctx| {
                let process = P::default();
                Box::pin(async move { process.run(ctx).await })
            })
        })
    }

    pub fn add_to_pool_with<F, Fut>(self, name: &str, size: usize, run: F) -> Self
    where
        F: FnOnce(ProcessContext) -> Fut + Clone + Send + 'static,
        Fut: Future<Output = ()> + 'static,
    {
        self.add_factories(name, size, || {
            let run = run.clone();
            Box::new(move |ctx| Box::pin(async move { run(ctx).await }))
        })
    }

    fn add_factories(
        mut self,
        name: &str,
        size: usize,
        factory: impl Fn() -> ProcessFactory,
    ) -> Self {
        let pool = self.pool(name);
        let global = self.pool(GLOBAL_POOL);
        (0..size).for_each(|_| {
            let id = self.next_pid;
            self.next_pid += 1;
            self.handles.push(Some(factory()));
            self.pools.entry(pool.clone()).or_default().push(id);
            self.pools.entry(global.clone()).or_default().push(id);
        });

        self
    }

    fn pool(&mut self, name: &str) -> PoolPtr {
        if let Some(pool) = self.pool_name_to_ptr.get(name) {
            return pool.clone();
        }
        let pool = Arc::new(Pool {
            id: self.next_pool_id,
            name: name.to_string(),
        });
        self.next_pool_id += 1;
        self.pool_name_to_ptr.insert(name.to_string(), pool.clone());
        pool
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
    pub fn default_latency(mut self, distr: LatencyDistribution) -> Self {
        self.default_latency = Some(distr);
        self
    }

    /// Configures latency between processes within the same named pool.
    pub fn within_pool_latency(mut self, pool: &str, distr: LatencyDistribution) -> Self {
        self.apply_latency(pool, pool, distr);
        self
    }

    /// Configures latency between processes in two different pools (symmetric).
    pub fn between_pool_latency(
        mut self,
        from: &str,
        to: &str,
        distr: LatencyDistribution,
    ) -> Self {
        self.apply_latency(from, to, distr);
        self
    }

    fn apply_latency(&mut self, from: &str, to: &str, distr: LatencyDistribution) {
        let from = self
            .pool_name_to_ptr
            .get(from)
            .unwrap_or_else(|| panic!("No pool found: {from}"))
            .clone();
        let to = self
            .pool_name_to_ptr
            .get(to)
            .unwrap_or_else(|| panic!("No pool found: {to}"))
            .clone();

        self.safe_parallel_window = std::cmp::min(self.safe_parallel_window, distr.safe());

        let key = if from <= to { (from, to) } else { (to, from) };
        self.pool_pair_to_latency.insert(key, distr);
    }

    /// Sets the bandwidth configuration used for any pool that has no
    /// explicit configuration set via [`SimulationBuilder::pool_bandwidth`].
    pub fn default_bandwidth(mut self, bandwidth: BandwidthConfig) -> Self {
        self.default_bandwidth = bandwidth;
        self
    }

    /// Sets amount of jiffies in one virtual second for bandwidth calculation.
    /// By default convertion value is 1000 jiffies per second.
    pub fn jiffies_per_second(mut self, jiffies_per_second: usize) -> Self {
        self.jiffies_per_second = jiffies_per_second;
        self
    }

    /// Configures per-process NIC bandwidth limits for processes in the named pool.
    pub fn pool_bandwidth(mut self, pool: &str, bandwidth: BandwidthConfig) -> Self {
        let pool = self
            .pool_name_to_ptr
            .get(pool)
            .expect("no pool found to apply bandwidth config")
            .clone();
        self.pool_to_bandwidth.insert(pool, bandwidth);
        self
    }

    /// Selects single-threaded execution mode (default).
    pub fn seq_sched(mut self) -> Self {
        self.threads = None;
        self
    }

    /// Selects parallel execution mode using the given number of worker threads.
    pub fn par_sched(mut self, threads: ThreadNumber) -> Self {
        self.threads = Some(threads);
        self
    }

    /// Breaks the link between two pids from `start` until `end`.
    pub fn break_link(mut self, start: Jiffies, end: Jiffies, pid1: Pid, pid2: Pid) -> Self {
        assert!(start <= end, "break end must not precede start");
        self.push_fault(start, FaultEvent::BreakLink { pid1, pid2 });
        self.push_fault(end, FaultEvent::RestoreLink { pid1, pid2 });
        self
    }

    /// Isolates a pid (breaks all its links) from `start` until `end`.
    pub fn isolate(mut self, start: Jiffies, end: Jiffies, pid: Pid) -> Self {
        assert!(start <= end, "isolation end must not precede start");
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
    pub fn build(mut self) -> Runner {
        Self::init_logger(self.simulation_name.clone());

        let mut user_pools: Vec<PoolPtr> = self
            .pool_name_to_ptr
            .values()
            .filter(|pool| pool.name != GLOBAL_POOL)
            .cloned()
            .collect();

        user_pools.sort();

        for i in 0..user_pools.len() {
            for j in i..user_pools.len() {
                let a = &user_pools[i];
                let b = &user_pools[j];

                if !self
                    .pool_pair_to_latency
                    .contains_key(&(a.clone(), b.clone()))
                {
                    if let Some(default_latency_distr) = self.default_latency {
                        self.apply_latency(&a.name, &b.name, default_latency_distr);
                    } else {
                        panic!(
                            "no latency configured for pool pair ({}, {}). Either configure it explicitly or set up a default latency distribution.",
                            a.name, b.name
                        )
                    }
                }
            }
        }

        for pool in &user_pools {
            self.pool_to_bandwidth
                .entry(pool.clone())
                .or_insert(self.default_bandwidth);
        }

        let topology = Topology::new_arc(
            self.handles.len(),
            self.pools,
            self.pool_pair_to_latency,
            self.pool_to_bandwidth,
        );
        let network = Network::new(self.seed, topology.clone(), self.jiffies_per_second);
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
            topology.clone(),
        );

        runner_core.seed_events(self.fault_events);

        match self.threads {
            None => {
                let runner = SeqRunner::new(runner_core, factories, self.seed);
                Runner::Seq(runner)
            }
            Some(threads) => {
                let workers = Workers::new(services, factories, threads, self.seed);
                let runner = ScalableRunner::new(runner_core, workers, self.safe_parallel_window);
                Runner::Par(runner)
            }
        }
    }
}
