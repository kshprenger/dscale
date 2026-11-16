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

use std::cell::Cell;

#[allow(unused_imports)]
use crate::topology::GLOBAL_POOL;
use crate::{Jiffies, Message, Pid, ProcessContext, TimerId};

thread_local! {
    pub(crate) static PROCESS_ACCESS: Cell<ProcessAccess> = const { Cell::new(ProcessAccess { pid: 0, now: Jiffies(0) }) };
}

#[derive(Default, Clone, Copy)]
pub(crate) struct ProcessAccess {
    pid: Pid,
    now: Jiffies,
}

pub(crate) struct MetadataScope(ProcessAccess);

pub(crate) fn scope(pid: Pid, now: Jiffies) -> MetadataScope {
    MetadataScope(PROCESS_ACCESS.replace(ProcessAccess { pid, now }))
}

impl Drop for MetadataScope {
    fn drop(&mut self) {
        PROCESS_ACCESS.set(self.0);
    }
}

pub(crate) fn with_metadata<R>(f: impl FnOnce(&Cell<ProcessAccess>) -> R) -> R {
    PROCESS_ACCESS.with(f)
}

pub(crate) struct ScopedMetadata<'a> {
    metadata: &'a Cell<ProcessAccess>,
    previous: ProcessAccess,
}

pub(crate) fn scope_in(
    metadata: &Cell<ProcessAccess>,
    pid: Pid,
    now: Jiffies,
) -> ScopedMetadata<'_> {
    ScopedMetadata {
        metadata,
        previous: metadata.replace(ProcessAccess { pid, now }),
    }
}

impl Drop for ScopedMetadata<'_> {
    fn drop(&mut self) {
        self.metadata.set(self.previous);
    }
}

/// Schedules a timer for the current process, firing after the given delay.
/// Returns a [`TimerId`] that will be passed to [`crate::Process::on_timer`].
#[doc = include_str!("../../docs/timer.md")]
pub fn schedule_timer_after(ctx: &ProcessContext, after: Jiffies) -> TimerId {
    ctx.schedule_timer_after(after)
}

/// Sends a message to all processes in [`GLOBAL_POOL`] (i.e. every process).
pub fn broadcast(ctx: &ProcessContext, message: impl Message + 'static) {
    ctx.broadcast(message)
}

/// Sends a message to all processes within the named pool.
pub fn broadcast_within_pool(
    ctx: &ProcessContext,
    pool: &'static str,
    message: impl Message + 'static,
) {
    ctx.broadcast_within_pool(pool, message)
}

/// Sends a message to the process with the given pid.
pub fn send(ctx: &ProcessContext, pid: Pid, message: impl Message + 'static) {
    ctx.send(pid, message)
}

/// Sends a message to a randomly chosen process from [`GLOBAL_POOL`].
pub fn send_random(ctx: &ProcessContext, message: impl Message + 'static) {
    ctx.send_random(message)
}

/// Sends a message to a randomly chosen process from the named pool.
pub fn send_random_from_pool(
    ctx: &ProcessContext,
    pool: &'static str,
    message: impl Message + 'static,
) {
    ctx.send_random_from_pool(pool, message)
}

/// Sends a message to all processes from the provided set of pids.
pub fn send_many(ctx: &ProcessContext, pid_set: &[Pid], message: impl Message + 'static) {
    ctx.send_many(pid_set, message)
}

/// Sends a message to all processes (excluding the current process).
pub fn send_other(ctx: &ProcessContext, message: impl Message + 'static) {
    ctx.send_other(message)
}

/// Returns the pid of the currently executing process.
pub fn pid() -> Pid {
    PROCESS_ACCESS.with(|metadata| metadata.get().pid)
}

/// Picks a random process pid from the named pool.
pub fn choose_from_pool(ctx: &ProcessContext, pool_name: &str) -> Pid {
    ctx.choose_from_pool(pool_name)
}

/// Returns current time.
pub fn now() -> Jiffies {
    PROCESS_ACCESS.with(|metadata| metadata.get().now)
}
