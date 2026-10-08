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

use std::{cmp::Reverse, hint};

use crate::{
    Jiffies, Pid,
    events::{Event, PidEvent, TimedEvent},
    process::{ProcessFactory, ProcessPtr},
    random::Seed,
    runners::{
        CompleteStatus,
        core::{HandleOutcome, RunnerCore},
    },
    services::{
        kv,
        process_access::{self, setup_process_access},
    },
};

pub struct SeqRunner {
    core: RunnerCore,
    procs: Vec<ProcessPtr>,
    factories: Vec<ProcessFactory>,
}

impl SeqRunner {
    pub(crate) fn new(core: RunnerCore, factories: Vec<ProcessFactory>, seed: Seed) -> Self {
        setup_process_access(seed, None);
        Self {
            core,
            procs: Vec::new(),
            factories,
        }
    }

    fn ensure_started(&mut self) {
        if self.core.mark_started() {
            let base_seed = self.core.seed;
            self.procs = std::mem::take(&mut self.factories)
                .into_iter()
                .enumerate()
                .map(|(pid, new)| {
                    process_access::prepare_pid(pid);
                    kv::set_seed(pid, base_seed + pid as u64); // Change seed a little bit and prevent resonance
                    new()
                })
                .collect();
            for pid in 0..self.procs.len() {
                self.core.event_queue.push(Reverse(TimedEvent {
                    invocation_time: Jiffies(0),
                    event: Event::Pid {
                        pid,
                        event: PidEvent::Start,
                    },
                }));
            }
        }
    }

    fn run_loop(&mut self, deadline: Jiffies, max_steps: Option<usize>) -> CompleteStatus {
        self.ensure_started();
        self.core.steps_made = 0;
        self.core.max_steps = max_steps;
        self.core.deadline = deadline;
        loop {
            if let Some(complete_status) = self.core.check_deadline() {
                return complete_status;
            }
            if let Some(complete_status) = self.core.check_steps() {
                return complete_status;
            }
            match self.core.event_queue.pop() {
                None => {
                    hint::cold_path();
                    return CompleteStatus::NoMoreEvents {
                        steps: self.core.steps_made,
                    };
                }
                Some(event) => {
                    self.step(event.0);
                }
            }
        }
    }

    fn step(&mut self, timed_event: TimedEvent) {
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
                        self.execute(pid, ready);
                        self.core.steps_made += 1;
                    }
                    HandleOutcome::Deferred(deferred) => {
                        self.core.event_queue.push(Reverse(deferred))
                    }
                    HandleOutcome::Discarded => {}
                }
            }
        }
    }

    fn execute(&mut self, pid: Pid, event: PidEvent) {
        let now = self.core.clock.now();
        process_access::prepare(pid, now);
        match event {
            PidEvent::Start => {
                hint::cold_path();
                self.procs[pid].on_start();
            }
            PidEvent::Message {
                source, message, ..
            } => {
                self.procs[pid].on_message(source, message);
            }
            PidEvent::Timer { id } => {
                self.procs[pid].on_timer(id);
            }
        }
        self.core
            .resolve_events(now, pid, process_access::take_events(), &mut |event| {
                Some(event)
            });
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
        let deadline = std::cmp::min(self.core.clock.now() + sub_budget, self.core.time_budget);
        self.run_loop(deadline, None)
    }
}
