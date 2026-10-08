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

use std::{
    cmp::Reverse,
    hint::{self},
    sync::Arc,
};

use log::{debug, trace};

use crate::{
    CompleteStatus, GLOBAL_POOL, Jiffies, Pid,
    events::{
        CompactEvent, Destination, Event, EventQueue, FaultEvent, MessageState, PidEvent,
        TimedEvent,
    },
    message::MessagePtr,
    network::{Network, NetworkPoll},
    random::Seed,
    runners::fault::FaultState,
    services::{self, Services, process_access::CompactEventBatch, setup_services},
    topology::Topology,
};

use super::clock::Clock;

/// Outcome of feeding a single pid event through the network state machine.
pub(crate) enum HandleOutcome {
    /// The event is ready to be executed by the target process.
    Ready(PidEvent),
    /// The event was rescheduled by the network and must be routed again.
    Deferred(TimedEvent),
    /// The event was dropped (e.g. a broken link).
    Discarded,
}

pub(crate) struct RunnerCore {
    pub(super) seed: Seed,
    pub(super) clock: Clock,
    network: Network,
    pub(super) event_queue: EventQueue,
    pub(super) time_budget: Jiffies,
    started: bool,
    fault: FaultState,
    pub(super) topology: Arc<Topology>,

    // CompleteStatus checks
    pub(super) max_steps: Option<usize>,
    pub(super) deadline: Jiffies,
    pub(super) steps_made: usize,
}

impl RunnerCore {
    pub fn new(
        services: Arc<Services>,
        seed: Seed,
        network: Network,
        time_budget: Jiffies,
        topology: Arc<Topology>,
    ) -> Self {
        setup_services(services);
        Self {
            seed,
            clock: Clock::default(),
            network,
            event_queue: EventQueue::new(),
            time_budget,
            started: false,
            fault: FaultState::new(),
            topology,
            max_steps: None,
            deadline: Jiffies(0),
            steps_made: 0,
        }
    }

    pub fn seed_events(&mut self, events: Vec<Reverse<TimedEvent>>) {
        for event in events {
            self.event_queue.push(event);
        }
        trace!("new event queue state:\n{:#?}", self.event_queue);
    }

    pub fn mark_started(&mut self) -> bool {
        if self.started {
            return false;
        }
        self.started = true;
        true
    }

    pub fn handle_pid_event(
        &mut self,
        invocation_time: Jiffies,
        pid: Pid,
        pid_event: PidEvent,
    ) -> HandleOutcome {
        match pid_event {
            PidEvent::Start => {
                hint::cold_path();
                HandleOutcome::Ready(pid_event)
            }
            PidEvent::Message { source, .. } => {
                match self.network.poll(invocation_time, pid, pid_event) {
                    NetworkPoll::Await(timed_event) => HandleOutcome::Deferred(timed_event),
                    NetworkPoll::Ready(event) => {
                        if self.fault.is_link_broken(pid, source) {
                            hint::cold_path();
                            debug!("Discarded network message, source: P{source}, target: P{pid}");
                            HandleOutcome::Discarded
                        } else {
                            HandleOutcome::Ready(event)
                        }
                    }
                }
            }
            PidEvent::Timer { .. } => HandleOutcome::Ready(pid_event),
        }
    }

    pub fn handle_fault_event(&mut self, event: FaultEvent) {
        match event {
            FaultEvent::BreakLink { pid1, pid2 } => {
                self.fault.break_link(pid1, pid2);
                debug!("Break link P{pid1}<->P{pid2}");
            }
            FaultEvent::RestoreLink { pid1, pid2 } => {
                self.fault.restore_link(pid1, pid2);
                debug!("Restored link P{pid1}<->P{pid2}");
            }
            FaultEvent::Isolate { pid } => {
                self.fault.isolate(pid);
                debug!("Isolated P{pid}");
            }
            FaultEvent::FinishIsolation { pid } => {
                self.fault.restore(pid);
                debug!("Restored P{pid}");
            }
        }
    }

    /// Resolves a task's scheduled effects into timed events.
    ///
    /// `local` is offered every event first; returning `None` means the caller
    /// took ownership of it (e.g. placed it in a process-local heap). An event
    /// handed back with `Some` is pushed onto the global event queue.
    pub fn resolve_events(
        &mut self,
        now: Jiffies,
        source: Pid,
        events: CompactEventBatch,
        local: &mut impl FnMut(TimedEvent) -> Option<TimedEvent>,
    ) {
        for event in events {
            match event {
                CompactEvent::Message {
                    destination,
                    message,
                } => self.resolve_network_event(now, source, destination, message, local),
                CompactEvent::Timer { id, fire_after } => {
                    let timed_event = Self::resolve_timer_event(now, source, id, fire_after);
                    if let Some(timed_event) = local(timed_event) {
                        self.event_queue.push(Reverse(timed_event));
                    }
                }
            }
        }
    }

    pub fn advance_time(&mut self, time: Jiffies) {
        self.clock.fast_forward(time);
    }

    fn resolve_network_event(
        &mut self,
        now: Jiffies,
        source: usize,
        destination: Destination,
        message: MessagePtr,
        local: &mut impl FnMut(TimedEvent) -> Option<TimedEvent>,
    ) {
        let mut enqueue = |source, target, message, fault: &FaultState| {
            if fault.is_link_broken(source, target) {
                hint::cold_path();
                debug!("Discarded network message, source: P{source}, target: P{target}");
                return;
            }
            match self.network.poll(
                now,
                target,
                PidEvent::Message {
                    source,
                    message,
                    state: MessageState::Init,
                },
            ) {
                NetworkPoll::Await(event) => {
                    if let Some(event) = local(event) {
                        self.event_queue.push(Reverse(event));
                    }
                }
                NetworkPoll::Ready(_) => unsafe { hint::unreachable_unchecked() },
            }
        };
        match destination {
            Destination::Single(target) => enqueue(source, target, message, &self.fault),
            Destination::Set(set) => {
                set.into_iter().for_each(|target| {
                    enqueue(source, target, message.clone(), &self.fault);
                });
            }
            Destination::Other => {
                self.topology
                    .list_pool(GLOBAL_POOL)
                    .iter()
                    .filter(|pid| **pid != source)
                    .for_each(|target| {
                        enqueue(source, *target, message.clone(), &self.fault);
                    });
            }
            Destination::Pool(pool) => {
                self.topology.list_pool(pool).iter().for_each(|target| {
                    enqueue(source, *target, message.clone(), &self.fault);
                });
            }
        }
    }

    fn resolve_timer_event(now: Jiffies, pid: usize, id: usize, fire_after: Jiffies) -> TimedEvent {
        TimedEvent {
            invocation_time: now + fire_after,
            event: Event::Pid {
                pid,
                event: PidEvent::Timer { id },
            },
        }
    }

    pub(super) fn check_steps(&self) -> Option<CompleteStatus> {
        if let Some(k) = self.max_steps {
            if self.steps_made >= k {
                hint::cold_path();
                return Some(CompleteStatus::Completed {
                    steps: self.steps_made,
                });
            }
        }
        None
    }

    pub(super) fn check_deadline(&self) -> Option<CompleteStatus> {
        let now = self.clock.now();
        if now >= self.deadline {
            hint::cold_path();
            if now >= self.time_budget {
                return Some(CompleteStatus::TimeBudgetExhausted {
                    steps: self.steps_made,
                });
            }
            return Some(CompleteStatus::Completed {
                steps: self.steps_made,
            });
        }
        None
    }
}

impl Drop for RunnerCore {
    fn drop(&mut self) {
        services::reset();
    }
}
