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
    events::{CompactEvent, Destination, Event, FaultEvent, PidEvent, TimeQueue, TimedEvent},
    message::MessagePtr,
    network::Network,
    random::Seed,
    runners::fault::FaultState,
    services::{self, Services, setup_services},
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
    pub(super) network: Network,
    pub(super) services: Arc<Services>,
    pub(super) event_queue: TimeQueue<TimedEvent>,
    pub(super) time_budget: Jiffies,
    started: bool,
    fault: FaultState,
    fault_events: Vec<Reverse<TimedEvent>>,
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
        setup_services(services.clone());
        Self {
            services,
            seed,
            clock: Clock::default(),
            network,
            event_queue: TimeQueue::default(),
            time_budget,
            started: false,
            fault: FaultState::new(),
            fault_events: Vec::new(),
            topology,
            max_steps: None,
            deadline: time_budget,
            steps_made: 0,
        }
    }

    pub fn seed_events(&mut self, events: Vec<Reverse<TimedEvent>>) {
        self.fault_events = events;
        self.fault_events.sort_unstable_by_key(|Reverse(event)| {
            let restore = matches!(
                event.event,
                Event::Fault(FaultEvent::RestoreLink { .. } | FaultEvent::FinishIsolation { .. })
            );
            Reverse((event.invocation_time, restore))
        });
        trace!("seeded faults:\n{:#?}", self.fault_events);
    }

    pub(super) fn next_fault_time(&self) -> Option<Jiffies> {
        self.fault_events
            .last()
            .map(|event| event.0.invocation_time)
    }

    fn fault_is_next(&self) -> bool {
        self.next_fault_time().is_some_and(|time| {
            self.event_queue
                .peek()
                .is_none_or(|event| time <= event.invocation_time)
        })
    }

    pub(super) fn peek_event(&self) -> Option<&TimedEvent> {
        if self.fault_is_next() {
            self.fault_events.last().map(|event| &event.0)
        } else {
            self.event_queue.peek()
        }
    }

    pub(super) fn pop_event(&mut self) -> Option<TimedEvent> {
        if self.fault_is_next() {
            self.fault_events.pop().map(|event| event.0)
        } else {
            self.event_queue.pop()
        }
    }

    pub(super) fn sub_deadline(&self, duration: Jiffies) -> Jiffies {
        Jiffies(self.clock.now().0.saturating_add(duration.0)).min(self.time_budget)
    }

    pub(super) fn slice_time(&self, time: Jiffies) -> Jiffies {
        if self.deadline < self.time_budget {
            time.min(self.deadline)
        } else {
            time
        }
    }

    pub fn mark_started(&mut self) -> bool {
        if self.started {
            return false;
        }
        self.started = true;
        true
    }

    #[inline(always)]
    pub fn handle_pid_event(
        &mut self,
        invocation_time: Jiffies,
        pid: Pid,
        mut event: PidEvent,
    ) -> HandleOutcome {
        if let PidEvent::Message {
            source,
            message,
            state,
        } = &mut event
        {
            if let Some(delay) =
                self.network
                    .advance_message(invocation_time, *source, pid, message, state)
            {
                return HandleOutcome::Deferred(event.at(pid, invocation_time + delay));
            }
            if self.fault.is_link_broken(pid, *source) {
                hint::cold_path();
                debug!("Discarded network message, source: P{source}, target: P{pid}");
                return HandleOutcome::Discarded;
            }
        }
        HandleOutcome::Ready(event)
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
    #[inline(always)]
    pub fn resolve_event(
        &mut self,
        now: Jiffies,
        source: Pid,
        event: CompactEvent,
        local: &mut impl FnMut(TimedEvent) -> Option<TimedEvent>,
    ) {
        match event {
            CompactEvent::Message {
                destination,
                message,
            } => self.resolve_network_event(now, source, destination, message, local),
            CompactEvent::Timer { id, fire_after } => {
                let timed_event = PidEvent::Timer { id }.at(source, now + fire_after);
                if let Some(timed_event) = local(timed_event) {
                    self.event_queue.push(timed_event);
                }
            }
        }
    }

    pub fn advance_time(&mut self, time: Jiffies) {
        self.clock.fast_forward(time);
    }

    #[inline(always)]
    fn resolve_network_event(
        &mut self,
        now: Jiffies,
        source: Pid,
        destination: Destination,
        message: MessagePtr,
        local: &mut impl FnMut(TimedEvent) -> Option<TimedEvent>,
    ) {
        let mut enqueue = {
            #[inline(always)]
            |target, message| {
                if self.fault.is_link_broken(source, target) {
                    hint::cold_path();
                    debug!("Discarded network message, source: P{source}, target: P{target}");
                    return;
                }
                let event = self.network.send(now, source, target, message);
                if let Some(event) = local(event) {
                    self.event_queue.push(event);
                }
            }
        };

        let (targets, exclude_source) = match &destination {
            Destination::Single(target) => return enqueue(*target, message),
            Destination::Set(set) => (set.as_slice(), false),
            Destination::Other => (self.topology.list_pool(GLOBAL_POOL), true),
            Destination::Pool(pool) => (self.topology.list_pool(pool), false),
        };
        for &target in targets {
            if !exclude_source || target != source {
                enqueue(target, message.clone());
            }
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
