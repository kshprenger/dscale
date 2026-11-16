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

use std::{future::Future, pin::Pin};

use crate::ProcessContext;

/// Unique identifier for a process within the simulation. Pids are assigned
/// sequentially starting from 0 in the order pools are added.
pub type Pid = usize;

/// Core trait for defining process behavior in the simulation.
///
/// Each process reacts to three kinds of events: startup, incoming messages,
/// and timer firings. Inside any handler you may call the global interaction
/// functions ([`crate::send`], [`crate::broadcast`], [`crate::schedule_timer_after`], etc.).
pub trait Process: Sized + Send + 'static {
    /// Called once when the simulation starts, before any messages are delivered.
    /// The process's own seed is available via [`crate::services::kv::seed`].

    /// Called when a message arrives from another process.

    /// Called when a previously scheduled timer fires.
    #[doc = include_str!("../docs/process.md")]
    fn run(self, ctx: ProcessContext) -> impl Future<Output = ()> + 'static;
}

pub(crate) type ProcessFuture = Pin<Box<dyn Future<Output = ()> + 'static>>;
pub(crate) type ProcessFactory = Box<dyn FnOnce(ProcessContext) -> ProcessFuture + Send>;
