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

use rustc_hash::FxHashMap;
use std::hash::Hash;

use crate::Pid;

fn canonical(pid1: Pid, pid2: Pid) -> (Pid, Pid) {
    if pid1 <= pid2 {
        (pid1, pid2)
    } else {
        (pid2, pid1)
    }
}

#[derive(Default)]
pub(crate) struct FaultState {
    broken_pairs: FxHashMap<(Pid, Pid), usize>,
    isolated: FxHashMap<Pid, usize>,
}

fn release<K: Hash + Eq>(active: &mut FxHashMap<K, usize>, key: &K) {
    let count = active.get_mut(key).expect("fault ended before it started");
    *count -= 1;
    if *count == 0 {
        active.remove(key);
    }
}

impl FaultState {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn break_link(&mut self, pid1: Pid, pid2: Pid) {
        *self.broken_pairs.entry(canonical(pid1, pid2)).or_default() += 1;
    }

    pub(crate) fn isolate(&mut self, pid: Pid) {
        *self.isolated.entry(pid).or_default() += 1;
    }

    pub(crate) fn restore(&mut self, pid: Pid) {
        release(&mut self.isolated, &pid);
    }

    pub(crate) fn restore_link(&mut self, pid1: Pid, pid2: Pid) {
        release(&mut self.broken_pairs, &canonical(pid1, pid2));
    }

    #[inline(always)]
    pub(crate) fn is_link_broken(&self, pid1: Pid, pid2: Pid) -> bool {
        self.isolated.contains_key(&pid1)
            || self.isolated.contains_key(&pid2)
            || self.broken_pairs.contains_key(&canonical(pid1, pid2))
    }
}
