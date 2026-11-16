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

//! Thread-safe key-value store for sharing state, metrics, or configuration
//! between processes or back to the host.
//!
//! These functions may be called from a process's `Default` implementation:
//! [`crate::SimulationBuilder::add_to_pool`] defers `P::default()` until the
//! simulation is built, so the store is already set up by the time it runs.
//! High modify load on the same key(s) under the parallel scheduler can
//! introduce contention.

use crate::{
    Pid, pid,
    random::Seed,
    services::{Services, with_services},
};

impl Services {
    pub(crate) fn kv_set<T: 'static + Send + Sync>(&self, key: &str, value: T) {
        self.kv_shard(key)
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.to_string(), Box::new(value));
    }
    pub(crate) fn kv_get<T: 'static + Clone + Send + Sync>(&self, key: &str) -> T {
        self.kv_shard(key)
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(key)
            .expect("no key")
            .downcast_ref::<T>()
            .cloned()
            .expect("wrong type cast")
    }
    pub(crate) fn kv_modify<T: 'static + Send + Sync>(&self, key: &str, f: impl FnOnce(&mut T)) {
        let mut shard = self
            .kv_shard(key)
            .write()
            .unwrap_or_else(|e| e.into_inner());
        let entry = shard.get_mut(key).expect("no key");
        f(entry.downcast_mut::<T>().expect("wrong type cast"));
    }
}

/// Stores a value under the given key, replacing any previous value.
pub fn set<T: 'static + Send + Sync>(key: &str, value: T) {
    with_services(|services| services.kv_set(key, value))
}

/// Retrieves a clone of the value stored under the given key.
/// Panics if the key is missing or the type does not match.
pub fn get<T: 'static + Clone + Send + Sync>(key: &str) -> T {
    with_services(|services| services.kv_get(key))
}

/// Mutates the value stored under the given key in place.
/// Panics if the key is missing or the type does not match.
pub fn modify<T: 'static + Send + Sync>(key: &str, f: impl FnOnce(&mut T)) {
    with_services(|services| services.kv_modify(key, f))
}

fn seed_key(pid: Pid) -> String {
    format!("__dscale_seed_{pid}")
}

pub(crate) fn set_seed(pid: Pid, seed: Seed) {
    set(&seed_key(pid), seed);
}

/// Returns the currently executing process's own seed, derived from the
/// simulation's base seed to avoid identical RNG streams across processes.
pub fn seed() -> Seed {
    get(&seed_key(pid()))
}
