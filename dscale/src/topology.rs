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

use rustc_hash::FxHashMap;

use crate::{LatencyDistribution, Pid, network::BandwidthConfig};

#[derive(PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct Pool {
    pub(crate) id: usize,
    pub(crate) name: String,
}

pub(crate) type PoolPtr = Arc<Pool>;
pub(crate) type PoolPairToLatency = FxHashMap<(PoolPtr, PoolPtr), LatencyDistribution>;
pub(crate) type PoolLatencyMatrix = Vec<Vec<Option<LatencyDistribution>>>;
pub(crate) type PoolToBandwidth = FxHashMap<PoolPtr, BandwidthConfig>;
pub(crate) type PoolBandwidthTable = Vec<BandwidthConfig>;
pub(crate) type PoolToProcs = FxHashMap<PoolPtr, Vec<Pid>>;
pub(crate) type ProcToPool = FxHashMap<Pid, PoolPtr>;
pub(crate) type PoolNameToPool = FxHashMap<String, PoolPtr>;

/// Implicit pool that contains every process.
pub const GLOBAL_POOL: &str = "global_pool";

#[derive(Debug)]
pub(crate) struct Topology {
    pool_to_procs: PoolToProcs,
    proc_to_pool: ProcToPool,
    pool_name_to_pool: PoolNameToPool,
    pool_latency_matrix: PoolLatencyMatrix,
    pool_bandwidth: PoolBandwidthTable,
}

impl Topology {
    pub(crate) fn new_arc(
        pool_to_procs: PoolToProcs,
        pool_pair_to_latency: PoolPairToLatency,
        pool_to_bandwidth: PoolToBandwidth,
    ) -> Arc<Self> {
        let proc_to_pool = pool_to_procs
            .iter()
            .filter(|(pool, _)| pool.name != GLOBAL_POOL)
            .flat_map(|(pool, procs)| procs.iter().map(move |&proc| (proc, pool.clone())))
            .collect::<ProcToPool>();

        let pool_name_to_pool = pool_to_procs
            .keys()
            .map(|pool| (pool.name.clone(), pool.clone()))
            .collect::<PoolNameToPool>();

        let num_pools = pool_to_procs.len();
        let mut pool_latency_matrix = vec![vec![None; num_pools]; num_pools];
        for ((from, to), distr) in pool_pair_to_latency {
            pool_latency_matrix[from.id][to.id] = Some(distr);
            pool_latency_matrix[to.id][from.id] = Some(distr);
        }

        let mut pool_bandwidth = vec![BandwidthConfig::default(); num_pools];
        for (pool, config) in pool_to_bandwidth {
            pool_bandwidth[pool.id] = config;
        }

        Arc::new(Self {
            pool_to_procs,
            proc_to_pool,
            pool_name_to_pool,
            pool_latency_matrix,
            pool_bandwidth,
        })
    }

    pub(crate) fn get_distribution(&self, from: Pid, to: Pid) -> LatencyDistribution {
        let from_pool = self.proc_to_pool.get(&from).expect("no pool").id;
        let to_pool = self.proc_to_pool.get(&to).expect("no pool").id;
        self.pool_latency_matrix[from_pool][to_pool].expect("no distr found")
    }

    pub(crate) fn get_bandwidth(&self, pid: Pid) -> BandwidthConfig {
        let pool = self.proc_to_pool.get(&pid).expect("no pool").id;
        self.pool_bandwidth[pool]
    }

    pub(crate) fn list_pool(&self, pool_name: &str) -> &[Pid] {
        let pool = self.pool_name_to_pool.get(pool_name).expect("no pool");
        self.pool_to_procs.get(pool).expect("invalid pool name")
    }
}
