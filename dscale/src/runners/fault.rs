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

use rustc_hash::FxHashSet;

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
    broken_pairs: FxHashSet<(Pid, Pid)>,
    isolated: FxHashSet<Pid>,
}

impl FaultState {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn break_link(&mut self, pid1: Pid, pid2: Pid) {
        self.broken_pairs.insert(canonical(pid1, pid2));
    }

    pub(crate) fn isolate(&mut self, pid: Pid) {
        self.isolated.insert(pid);
    }

    pub(crate) fn restore(&mut self, pid: Pid) {
        self.isolated.remove(&pid);
    }

    pub(crate) fn restore_link(&mut self, pid1: Pid, pid2: Pid) {
        self.broken_pairs.remove(&canonical(pid1, pid2));
    }

    #[inline(always)]
    pub(crate) fn is_link_broken(&self, pid1: Pid, pid2: Pid) -> bool {
        self.isolated.contains(&pid1)
            || self.isolated.contains(&pid2)
            || self.broken_pairs.contains(&canonical(pid1, pid2))
    }
}
