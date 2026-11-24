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

use crate::{
    LatencyDistribution, Pid,
    network::{BandwidthConfig, PreparedLatency},
};

#[derive(PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct Pool {
    pub(crate) id: usize,
    pub(crate) name: String,
}

pub(crate) type PoolPtr = Arc<Pool>;
pub(crate) type PoolPairToLatency = FxHashMap<(PoolPtr, PoolPtr), LatencyDistribution>;
pub(crate) type PoolLatencyMatrix = Vec<Option<PreparedLatency>>;
pub(crate) type PoolToBandwidth = FxHashMap<PoolPtr, BandwidthConfig>;
pub(crate) type PoolBandwidthTable = Vec<BandwidthConfig>;
pub(crate) type PoolToProcs = FxHashMap<PoolPtr, Vec<Pid>>;
pub(crate) type ProcToPool = Vec<usize>;

/// Implicit pool that contains every process.
pub const GLOBAL_POOL: &str = "global_pool";

#[derive(Debug)]
pub(crate) struct Topology {
    members_by_name: FxHashMap<String, Vec<Pid>>,
    proc_to_pool: ProcToPool,
    pool_latency_matrix: PoolLatencyMatrix,
    num_pools: usize,
    pool_bandwidth: PoolBandwidthTable,
}

impl Topology {
    pub(crate) fn new_arc(
        num_procs: usize,
        pool_to_procs: PoolToProcs,
        pool_pair_to_latency: PoolPairToLatency,
        pool_to_bandwidth: PoolToBandwidth,
    ) -> Arc<Self> {
        let mut proc_to_pool = vec![None; num_procs];
        for (pool, procs) in &pool_to_procs {
            if pool.name != GLOBAL_POOL {
                for &pid in procs {
                    proc_to_pool[pid] = Some(pool.id);
                }
            }
        }

        let num_pools = pool_to_procs.len();
        let mut pool_latency_matrix = vec![None; num_pools * num_pools];
        for ((from, to), distr) in pool_pair_to_latency {
            let distr = PreparedLatency::new(distr);
            pool_latency_matrix[from.id * num_pools + to.id] = Some(distr);
            pool_latency_matrix[to.id * num_pools + from.id] = Some(distr);
        }

        let mut pool_bandwidth = vec![BandwidthConfig::default(); num_pools];
        for (pool, config) in pool_to_bandwidth {
            pool_bandwidth[pool.id] = config;
        }

        Arc::new(Self {
            members_by_name: pool_to_procs
                .into_iter()
                .map(|(pool, pids)| (pool.name.clone(), pids))
                .collect(),
            proc_to_pool: proc_to_pool
                .into_iter()
                .map(|id| id.expect("no pool"))
                .collect(),

            pool_latency_matrix,
            num_pools,
            pool_bandwidth,
        })
    }

    fn pool_id(&self, pid: Pid) -> usize {
        *self.proc_to_pool.get(pid).expect("no pool")
    }

    #[inline(always)]
    pub(crate) fn get_distribution(&self, from: Pid, to: Pid) -> &PreparedLatency {
        let from_pool = self.pool_id(from);
        let to_pool = self.pool_id(to);
        self.pool_latency_matrix[from_pool * self.num_pools + to_pool]
            .as_ref()
            .expect("no distr found")
    }

    pub(crate) fn get_bandwidth(&self, pid: Pid) -> BandwidthConfig {
        let pool = self.pool_id(pid);
        self.pool_bandwidth[pool]
    }

    pub(crate) fn list_pool(&self, pool_name: &str) -> &[Pid] {
        self.members_by_name.get(pool_name).expect("no pool")
    }
}
