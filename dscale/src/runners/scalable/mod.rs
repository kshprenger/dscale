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

mod lazy_heap;
pub(crate) mod task;
mod thread_number;
mod workers;

use log::trace;
pub use thread_number::ThreadNumber;
pub(crate) use workers::Workers;

use std::{cmp::Reverse, collections::BinaryHeap, hint};

use crate::{
    Pid,
    events::{Event, PidEvent, TimedEvent},
    jiffy::Jiffies,
    runners::{
        CompleteStatus,
        core::{HandleOutcome, RunnerCore},
        scalable::task::{PendingEvent, TaskIndex, TaskResult},
    },
    unique_id,
};

struct PidMask {
    words: Vec<u64>,
}

impl PidMask {
    fn new(num_procs: usize) -> Self {
        Self {
            words: vec![0; num_procs.div_ceil(64)],
        }
    }

    fn insert(&mut self, pid: Pid) {
        self.words[pid / 64] |= 1 << (pid % 64);
    }

    fn remove(&mut self, pid: Pid) {
        self.words[pid / 64] &= !(1 << (pid % 64));
    }
}

fn pids_in_word(word: usize, mut bits: u64) -> impl Iterator<Item = Pid> {
    std::iter::from_fn(move || {
        if bits == 0 {
            return None;
        }
        let pid = word * 64 + bits.trailing_zeros() as usize;
        bits &= bits - 1;
        Some(pid)
    })
}

struct LocalQueues {
    window: Jiffies,
    heaps: Vec<BinaryHeap<Reverse<PendingEvent>>>,
    nonempty: PidMask,
}

impl LocalQueues {
    fn new(num_procs: usize, window: Jiffies) -> Self {
        Self {
            window,
            heaps: (0..num_procs).map(|_| BinaryHeap::new()).collect(),
            nonempty: PidMask::new(num_procs),
        }
    }

    fn try_push(&mut self, now: Jiffies, timed: TimedEvent) -> Option<TimedEvent> {
        match timed.event {
            Event::Pid { pid, event } if timed.invocation_time - now <= self.window => {
                self.heaps[pid].push(Reverse(PendingEvent {
                    task_id: (timed.invocation_time, unique_id()),
                    event,
                }));
                self.nonempty.insert(pid);
                None
            }
            _ => Some(timed),
        }
    }

    fn pop(&mut self, pid: Pid) -> Option<PendingEvent> {
        let heap = &mut self.heaps[pid];
        let Reverse(event) = heap.pop()?;
        if heap.is_empty() {
            self.nonempty.remove(pid);
        }
        Some(event)
    }

    fn head_times(&self) -> impl Iterator<Item = Jiffies> {
        self.nonempty
            .words
            .iter()
            .enumerate()
            .flat_map(|(word, &bits)| pids_in_word(word, bits))
            .map(|pid| self[pid].peek().expect("indexed heap is empty").0.task_id.0)
    }
}

impl std::ops::Index<Pid> for LocalQueues {
    type Output = BinaryHeap<Reverse<PendingEvent>>;

    fn index(&self, pid: Pid) -> &Self::Output {
        &self.heaps[pid]
    }
}

pub struct ScalableRunner {
    core: RunnerCore,
    workers: Workers,
    on_execution: TaskIndex,
    // Whether a process currently has a task executing in the thread pool.
    busy: PidMask,
    // Per-process heap of events that lie within the window, ordered by invocation time.
    // Events outside the window live in the global queue and are fed here as time advances.
    local: LocalQueues,
    // While suspended (between run calls) no tasks are spawned from local heaps.
    suspended: bool,
}

impl ScalableRunner {
    pub(crate) fn new(core: RunnerCore, workers: Workers, safe_window: Jiffies) -> Self {
        log::warn!("Parallel safe window is {safe_window}");
        let num_procs = workers.num_procs();
        Self {
            core,
            workers,

            on_execution: TaskIndex::new(4 * num_procs),
            busy: PidMask::new(num_procs),
            local: LocalQueues::new(num_procs, safe_window),
            suspended: false,
        }
    }

    fn ensure_started(&mut self) {
        if self.core.mark_started() {
            self.workers.start();
            for pid in 0..self.workers.num_procs() {
                self.route(PidEvent::Start.at(pid, Jiffies(0)));
            }
        }
    }

    /// Routes a scheduled event to the target process's local heap when it lies
    /// within the current window, or to the global queue otherwise.
    fn route(&mut self, timed_event: TimedEvent) {
        match timed_event.event {
            Event::Fault(event) => {
                hint::cold_path();
                // Do not spawn faults.
                // This also leads to the fact faults will not be counted as steps.
                self.core.handle_fault_event(event);
            }
            Event::Pid { .. } => {
                if let Some(event) = self.local.try_push(self.core.clock.now(), timed_event) {
                    self.core.event_queue.push(Reverse(event));
                }
            }
        }
    }

    /// Moves events that entered the window from the global queue into local heaps.
    fn feed_local(&mut self) {
        let now = self.core.clock.now();
        while let Some(next_event) = self.core.event_queue.peek() {
            let t = next_event.0.invocation_time;
            if t > now && t - now > self.local.window {
                break;
            }

            let Reverse(event) = self.core.event_queue.pop().expect("peeked event is queued");
            self.route(event);
        }
    }

    /// Spawns at most one task for the given process, keeping its events sequential.
    /// Returns whether a task was spawned.
    fn dispatch(&mut self, pid: Pid) -> bool {
        while let Some(pending) = self.local.pop(pid) {
            let time = pending.task_id.0;
            match self.core.handle_pid_event(time, pid, pending.event) {
                HandleOutcome::Ready(event) => {
                    self.on_execution.push(Reverse(pending.task_id));
                    self.busy.insert(pid);
                    self.workers.spawn_event(pending.task_id, pid, event);
                    return true;
                }
                HandleOutcome::Deferred(deferred) => self.route(deferred),
                HandleOutcome::Discarded => {}
            }
        }
        false
    }

    fn dispatch_all(&mut self) {
        if self.suspended {
            return;
        }
        for word in 0..self.busy.words.len() {
            let ready = self.local.nonempty.words[word] & !self.busy.words[word];
            for pid in pids_in_word(word, ready) {
                self.dispatch(pid);
            }
        }
    }
}

impl ScalableRunner {
    pub(crate) fn run_full_budget(&mut self) -> CompleteStatus {
        self.run(None, self.core.time_budget)
    }

    pub(crate) fn run_steps(&mut self, k: usize) -> CompleteStatus {
        self.run(Some(k), self.core.time_budget)
    }

    pub(crate) fn run_sub_budget(&mut self, sub_budget: Jiffies) -> CompleteStatus {
        let deadline = std::cmp::min(self.core.clock.now() + sub_budget, self.core.time_budget);
        self.run(None, deadline)
    }
}

impl ScalableRunner {
    fn run(&mut self, max_steps: Option<usize>, deadline: Jiffies) -> CompleteStatus {
        self.ensure_started();
        let status = self.coordinate(max_steps, deadline);
        self.join_workers();
        status
    }

    fn coordinate(&mut self, max_steps: Option<usize>, deadline: Jiffies) -> CompleteStatus {
        self.suspended = false;
        self.core.steps_made = 0;
        self.core.max_steps = max_steps;
        self.core.deadline = deadline;
        self.try_advance(); // May be this is not the first coordinate call. (suspended from previous run before try_advance())
        loop {
            if let Some(complete_status) = self.core.check_steps() {
                return complete_status;
            }

            if self.on_execution.is_empty() {
                hint::cold_path();
                return CompleteStatus::NoMoreEvents {
                    steps: self.core.steps_made,
                };
            }

            match self.workers.next_result() {
                Ok(first) => {
                    self.ingest(first);
                    if let Some(complete_status) = self.core.check_deadline() {
                        return complete_status;
                    }
                    if let Some(complete_status) = self.core.check_steps() {
                        return complete_status;
                    }
                    while let Some(result) = self.workers.try_next_result() {
                        self.ingest(result);
                        if let Some(complete_status) = self.core.check_steps() {
                            return complete_status;
                        }
                    }
                    self.try_advance();
                }
                Err(_) => {
                    unreachable!("unexpected worker disconnection")
                }
            }
        }
    }

    fn ingest(&mut self, task_result: TaskResult) {
        trace!("ingesting task result:\n{:#?}", task_result);
        self.core.steps_made += 1;
        let source = task_result.pid;
        let now = task_result.invocation_time;
        let now_clock = self.core.clock.now();
        self.core
            .resolve_events(now, source, task_result.events, &mut |timed| {
                self.local.try_push(now_clock, timed)
            });
        self.on_execution.remove(Reverse(task_result.id));
        self.busy.remove(source);
    }

    fn try_advance(&mut self) {
        self.try_move_window();
        self.feed_local();
        self.dispatch_all();
    }

    fn try_move_window(&mut self) {
        let now = self.core.clock.now();
        let in_flight = self.on_execution.peek().map(|Reverse((time, _))| *time);
        let global = self
            .core
            .event_queue
            .peek()
            .map(|Reverse(e)| e.invocation_time);
        let local = self.local.head_times();

        let mut next = None;
        for time in in_flight.into_iter().chain(global).chain(local) {
            if time <= now {
                return;
            }
            if next.is_none_or(|earliest| time < earliest) {
                next = Some(time);
            }
        }

        if let Some(next) = next {
            self.core.advance_time(next);
        }
    }

    fn join_workers(&mut self) {
        // Suspend dispatching but keep ingesting so in-flight events are not lost
        // and can be resumed by the next run call.
        self.suspended = true;
        while !self.on_execution.is_empty() {
            match self.workers.next_result() {
                Ok(result) => self.ingest(result),
                Err(_) => unreachable!("unexpected worker disconnection"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cmp::Reverse;

    use crate::{
        Jiffies, LatencyDistribution, MessagePtr, Pid, Process, Runner, Seed, SimulationBuilder,
        ThreadNumber, TimerId,
        events::{Event, PidEvent, TimedEvent},
        now, pid, schedule_timer_after,
        services::kv,
    };

    const FIRINGS: &str = "in_window_timer_firings";

    #[derive(Default)]
    struct DelayedTimer {
        scheduled: Option<TimerId>,
    }

    impl Process for DelayedTimer {
        fn on_start(&mut self) {
            let delay = if pid() == 0 { Jiffies(9) } else { Jiffies(15) };
            self.scheduled = Some(schedule_timer_after(delay));
        }

        fn on_message(&mut self, _from: Pid, _message: MessagePtr) {}

        fn on_timer(&mut self, id: TimerId) {
            kv::modify::<Vec<(Pid, Jiffies)>>(FIRINGS, |firings| {
                firings.push((pid(), now()));
            });
            // pid 0 schedules a follow-up timer one jiffy later: it lies inside
            // the safe window and must not be lost.
            if pid() == 0 && self.scheduled == Some(id) {
                self.scheduled = None;
                schedule_timer_after(Jiffies(1));
            }
        }
    }

    fn build(par: bool) -> Runner {
        let builder = SimulationBuilder::new()
            .add_to_pool::<DelayedTimer>("pool", 2)
            .within_pool_latency("pool", LatencyDistribution::Constant { value: Jiffies(10) })
            .time_budget(Jiffies(1_000))
            .seed(Seed::default());

        if par {
            builder.par_sched(ThreadNumber::Specific(1)).build()
        } else {
            builder.seq_sched().build()
        }
    }

    #[test]
    fn in_window_timer_is_delivered() {
        let mut expected = vec![(0, Jiffies(9)), (0, Jiffies(10)), (1, Jiffies(15))];
        expected.sort_unstable();

        for par in [false, true] {
            let mut runner = build(par);
            kv::set(FIRINGS, Vec::<(Pid, Jiffies)>::new());
            runner.run_full_budget();
            let mut observed = kv::get::<Vec<(Pid, Jiffies)>>(FIRINGS);
            observed.sort_unstable();
            assert_eq!(observed, expected, "par = {par}");
        }
    }

    /// The window must never advance past an event that has not executed yet,
    /// even when the only in-flight task is scheduled later. Otherwise an
    /// in-window event still sitting in the global queue gets skipped, and its
    /// time underflows on the following window move.
    #[test]
    fn window_move_does_not_skip_pending_event() {
        let mut runner = build(true);
        let Runner::Par(par) = &mut runner else {
            unreachable!("expected a parallel runner")
        };

        // A task at time 15 is executing; a timer at time 10 was just scheduled
        // by a task that ran at time 9 (inside the window).
        par.on_execution.push(Reverse((Jiffies(15), 0)));
        par.core.advance_time(Jiffies(9));
        par.core.event_queue.push(Reverse(TimedEvent {
            invocation_time: Jiffies(10),
            event: Event::Pid {
                pid: 0,
                event: PidEvent::Timer { id: 1 },
            },
        }));

        par.try_move_window();
        assert_eq!(par.core.clock.now(), Jiffies(10));

        par.feed_local();
        assert!(par.core.event_queue.is_empty());
        assert_eq!(par.local[0].len(), 1);
    }
}
