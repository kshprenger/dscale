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

use std::{hint, rc::Rc};

use crate::{
    ProcessEvent,
    runtime::{ExecutorState, PollTurn, ProcessSlot},
};

use crate::{
    Jiffies, Pid,
    events::{CompactEvent, Destination, Event, PidEvent, TimedEvent},
    process::ProcessFactory,
    random::Seed,
    runners::{
        CompleteStatus,
        core::{HandleOutcome, RunnerCore},
    },
    services::kv,
};

pub struct SeqRunner {
    procs: Vec<ProcessSlot>,
    executor: Rc<ExecutorState>,
    factories: Vec<ProcessFactory>,
    core: RunnerCore,
    direct_network: bool,
}

impl SeqRunner {
    pub(crate) fn new(core: RunnerCore, factories: Vec<ProcessFactory>, seed: Seed) -> Self {
        let executor = Rc::new(ExecutorState::new(core.services.clone(), seed));
        Self {
            direct_network: core.next_fault_time().is_none() && core.network.is_unbounded(),
            core,
            procs: Vec::new(),
            factories,
            executor,
        }
    }

    fn ensure_started(&mut self) {
        if self.core.mark_started() {
            let base_seed = self.core.seed;
            self.procs = std::mem::take(&mut self.factories)
                .into_iter()
                .enumerate()
                .map(|(pid, new)| {
                    kv::set_seed(pid, base_seed + pid as u64); // Change seed a little bit and prevent resonance
                    ProcessSlot::new(pid, base_seed + pid as u64, self.executor.clone(), new)
                })
                .collect();
            for pid in 0..self.procs.len() {
                self.core
                    .event_queue
                    .push(PidEvent::Start.at(pid, Jiffies(0)));
            }
        }
    }

    fn run_loop(&mut self, deadline: Jiffies, max_steps: Option<usize>) -> CompleteStatus {
        crate::services::process_access::with_metadata(|metadata| {
            if self.core.next_fault_time().is_none()
                && deadline == self.core.time_budget
                && max_steps.is_none()
            {
                self.run_loop_with_metadata::<true>(deadline, max_steps, metadata)
            } else {
                self.run_loop_with_metadata::<false>(deadline, max_steps, metadata)
            }
        })
    }

    fn run_loop_with_metadata<const FULL_UNINTERRUPTED: bool>(
        &mut self,
        deadline: Jiffies,
        max_steps: Option<usize>,
        metadata: &std::cell::Cell<crate::services::process_access::ProcessAccess>,
    ) -> CompleteStatus {
        crate::services::setup_services(self.core.services.clone());
        self.ensure_started();
        self.core.steps_made = 0;
        self.core.max_steps = max_steps;
        self.core.deadline = deadline;
        loop {
            if let Some(complete_status) = self.core.check_deadline() {
                return complete_status;
            }
            if !FULL_UNINTERRUPTED && let Some(complete_status) = self.core.check_steps() {
                return complete_status;
            }
            if !FULL_UNINTERRUPTED
                && deadline < self.core.time_budget
                && let Some(next) = self.core.peek_event()
                && next.invocation_time > deadline
                && self.live_event(next)
            {
                self.core.advance_time(deadline);
                continue;
            }
            let next = if FULL_UNINTERRUPTED {
                self.core.event_queue.pop()
            } else {
                self.core.pop_event()
            };
            let Some(event) = next else {
                hint::cold_path();
                return CompleteStatus::NoMoreEvents {
                    steps: self.core.steps_made,
                };
            };
            if self.live_event(&event) {
                self.step::<FULL_UNINTERRUPTED>(event, metadata);
            }
        }
    }

    fn live_event(&self, timed_event: &TimedEvent) -> bool {
        let Event::Pid { pid, event } = &timed_event.event else {
            return true;
        };
        let proc = &self.procs[*pid];
        proc.is_alive()
            && match event {
                PidEvent::Wake { token } => proc.live_sleep(*token),
                PidEvent::Runnable => proc.is_runnable(),
                _ => true,
            }
    }

    fn step<const FULL_UNINTERRUPTED: bool>(
        &mut self,
        timed_event: TimedEvent,
        metadata: &std::cell::Cell<crate::services::process_access::ProcessAccess>,
    ) {
        self.core.advance_time(timed_event.invocation_time);
        match timed_event.event {
            Event::Fault(event) => {
                hint::cold_path();
                self.core.handle_fault_event(event);
                // Faults does not count in steps
            }
            Event::Pid { pid, event } => {
                match self
                    .core
                    .handle_pid_event(timed_event.invocation_time, pid, event)
                {
                    HandleOutcome::Ready(ready) => {
                        self.deliver(
                            pid,
                            ready,
                            metadata,
                            FULL_UNINTERRUPTED
                                && self.direct_network
                                && self.core.event_queue.is_empty(),
                        );
                    }
                    HandleOutcome::Deferred(deferred) => self.core.event_queue.push(deferred),
                    HandleOutcome::Discarded => {}
                }
            }
        }
    }

    fn deliver(
        &mut self,
        mut pid: Pid,
        event: PidEvent,
        metadata: &std::cell::Cell<crate::services::process_access::ProcessAccess>,
        sparse: bool,
    ) {
        let mut wake = None;
        let mut input = match event {
            PidEvent::Message {
                source, message, ..
            } => Some(ProcessEvent::Message {
                from: source,
                message,
            }),
            PidEvent::Timer { id } => Some(ProcessEvent::Timer { id }),
            PidEvent::Wake { token } => {
                wake = Some(token);
                None
            }
            PidEvent::Runnable | PidEvent::Start => None,
        };
        loop {
            let slot = &mut self.procs[pid];
            if let Some(event) = input {
                let accepted = slot.accepts(&event);
                slot.enqueue(Some(event));
                if !accepted {
                    return;
                }
            }
            slot.set_runnable(false);
            let now = self.core.clock.now();
            if let Some(token) = wake.take() {
                slot.wake_sleep(now, token);
            }
            let outcome = slot.poll_turn(pid, now, metadata);
            self.core.steps_made += 1;
            let mut effects = self.executor.effects.borrow_mut();
            if effects.len() == 1 {
                match effects.pop().unwrap() {
                    CompactEvent::Message {
                        destination: Destination::Single(target),
                        message,
                    } if sparse
                        && !outcome.self_wake
                        && !slot.has_sleeps()
                        && now < self.core.deadline =>
                    {
                        drop(effects);
                        let time = outcome.time + self.core.network.propagation_delay(pid, target);
                        if !self.procs[target].is_alive() {
                            return;
                        }
                        self.core.advance_time(time);
                        input = Some(ProcessEvent::Message { from: pid, message });
                        pid = target;
                        continue;
                    }
                    effect => self
                        .core
                        .resolve_event(outcome.time, pid, effect, &mut Some),
                }
            } else {
                for effect in effects.drain(..) {
                    self.core
                        .resolve_event(outcome.time, pid, effect, &mut Some);
                }
            }
            drop(effects);
            if outcome.self_wake || self.procs[pid].has_sleeps() {
                self.schedule_waits(pid, outcome);
            }
            return;
        }
    }

    #[cold]
    fn schedule_waits(&mut self, pid: Pid, outcome: PollTurn) {
        if self.procs[pid].has_sleeps() {
            for sleep in self.procs[pid].wait_summary().sleeps {
                if !sleep.ready && sleep.new {
                    self.core
                        .event_queue
                        .push(PidEvent::Wake { token: sleep.token }.at(pid, sleep.deadline));
                }
            }
        }
        if outcome.self_wake {
            if !self.procs[pid].is_runnable() {
                self.procs[pid].set_runnable(true);
                self.core
                    .event_queue
                    .push(PidEvent::Runnable.at(pid, outcome.time));
            }
        }
    }
}

impl SeqRunner {
    pub(crate) fn run_full_budget(&mut self) -> CompleteStatus {
        self.run_loop(self.core.time_budget, None)
    }

    pub(crate) fn run_steps(&mut self, k: usize) -> CompleteStatus {
        self.run_loop(self.core.time_budget, Some(k))
    }

    pub(crate) fn run_sub_budget(&mut self, sub_budget: Jiffies) -> CompleteStatus {
        let deadline = self.core.sub_deadline(sub_budget);
        self.run_loop(deadline, None)
    }
}
