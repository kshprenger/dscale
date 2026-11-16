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

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, VecDeque},
    hint,
};

use crate::{
    Pid, ProcessEvent,
    events::{Event, PidEvent, TimeQueue, TimedEvent},
    jiffy::Jiffies,
    runners::{
        CompleteStatus,
        core::{HandleOutcome, RunnerCore},
        scalable::task::{PendingEvent, TaskIndex, TaskResult},
    },
    runtime::{InputBatch, WaitSummary, WakeBatch, context::ConsumerKind},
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

    fn contains(&self, pid: Pid) -> bool {
        self.words[pid / 64] & (1 << (pid % 64)) != 0
    }

    fn pids(&self) -> impl Iterator<Item = Pid> {
        self.words
            .iter()
            .enumerate()
            .flat_map(|(word, &bits)| pids_in_word(word, bits))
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
    heaps: Vec<TimeQueue<PendingEvent>>,
    nonempty: PidMask,
}

impl LocalQueues {
    fn new(num_procs: usize, window: Jiffies) -> Self {
        Self {
            window,
            heaps: (0..num_procs).map(|_| TimeQueue::default()).collect(),
            nonempty: PidMask::new(num_procs),
        }
    }

    fn horizon(&self, now: Jiffies) -> Jiffies {
        Jiffies(now.0.saturating_add(self.window.0))
    }

    fn push(&mut self, pid: Pid, time: Jiffies, event: PidEvent) {
        self.heaps[pid].push(PendingEvent { time, event });
        self.nonempty.insert(pid);
    }

    fn try_push(&mut self, now: Jiffies, timed: TimedEvent) -> Option<TimedEvent> {
        match timed.event {
            Event::Pid { pid, event } if timed.invocation_time <= self.horizon(now) => {
                self.push(pid, timed.invocation_time, event);
                None
            }
            _ => Some(timed),
        }
    }

    fn pop(&mut self, pid: Pid) -> Option<PendingEvent> {
        let heap = &mut self.heaps[pid];
        let event = heap.pop()?;
        if heap.is_empty() {
            self.nonempty.remove(pid);
        }
        Some(event)
    }

    fn clear(&mut self, pid: Pid) {
        self.heaps[pid].clear();
        self.nonempty.remove(pid);
    }

    fn head_times(&self) -> impl Iterator<Item = Jiffies> {
        self.nonempty
            .pids()
            .map(|pid| self[pid].peek().expect("indexed heap is empty").time)
    }
}

impl std::ops::Index<Pid> for LocalQueues {
    type Output = TimeQueue<PendingEvent>;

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
    alive: Vec<bool>,
    waits: Vec<WaitSummary>,
    pending: Vec<VecDeque<(Jiffies, ProcessEvent)>>,
    buffered: PidMask,
    last_time: Vec<Jiffies>,
    runnable: Vec<bool>,
    in_flight: usize,
    dispatch_cursor: Pid,
    ready: BinaryHeap<Reverse<(Jiffies, Pid)>>,
    processed_time: Jiffies,
    boundary_reached: bool,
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
            suspended: true,
            alive: vec![true; num_procs],
            waits: vec![WaitSummary::default(); num_procs],
            pending: (0..num_procs).map(|_| VecDeque::new()).collect(),
            buffered: PidMask::new(num_procs),
            last_time: vec![Jiffies(0); num_procs],
            runnable: vec![false; num_procs],
            in_flight: 0,
            dispatch_cursor: 0,
            ready: BinaryHeap::new(),
            processed_time: Jiffies(0),
            boundary_reached: false,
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

    fn live_event(&self, pid: Pid, event: &PidEvent) -> bool {
        self.alive[pid]
            && match event {
                PidEvent::Wake { token } => self.waits[pid]
                    .sleeps
                    .iter()
                    .any(|wait| wait.token == *token && !wait.ready),
                PidEvent::Runnable => self.runnable[pid],
                _ => true,
            }
    }

    fn prune_global(&mut self) {
        loop {
            let stale = self
                .core
                .event_queue
                .peek()
                .is_some_and(|event| match &event.event {
                    Event::Pid { pid, event } => !self.live_event(*pid, event),
                    Event::Fault(_) => false,
                });
            if !stale {
                break;
            }
            self.core.event_queue.pop();
        }
    }

    fn prune(&mut self) {
        self.prune_global();
        for word in 0..self.local.nonempty.words.len() {
            for pid in pids_in_word(word, self.local.nonempty.words[word]) {
                self.prune_pid(pid);
            }
        }
    }

    fn prune_pid(&mut self, pid: Pid) {
        while self.local[pid]
            .peek()
            .is_some_and(|event| !self.live_event(pid, &event.event))
        {
            self.local.pop(pid);
        }
    }

    fn accepts(&self, pid: Pid, input: &ProcessEvent) -> bool {
        match self.waits[pid].consumer {
            Some(ConsumerKind::Event) => true,
            Some(ConsumerKind::Message) => matches!(input, ProcessEvent::Message { .. }),
            None => false,
        }
    }

    fn ready_input_time(&self, pid: Pid) -> Option<Jiffies> {
        if !self.alive[pid] || self.busy.contains(pid) {
            return None;
        }
        let input = match self.waits[pid].consumer? {
            ConsumerKind::Event => self.pending[pid].front(),
            ConsumerKind::Message => self.pending[pid]
                .iter()
                .find(|(_, event)| matches!(event, ProcessEvent::Message { .. })),
        };
        input.map(|(time, _)| (*time).max(self.last_time[pid]))
    }

    fn next_time(&mut self) -> Option<Jiffies> {
        let executing = self.on_execution.peek().map(|event| event.0.0);
        let global = self.core.peek_event().map(|event| event.invocation_time);
        let local = self.local.head_times().min();
        let pending = self
            .buffered
            .pids()
            .filter_map(|pid| self.ready_input_time(pid))
            .min();
        [executing, global, local, pending]
            .into_iter()
            .flatten()
            .min()
    }

    fn settle_clock(&mut self) {
        self.prune();
        let next = self.next_time().unwrap_or(self.processed_time);
        let settled = self.core.slice_time(self.processed_time.min(next));
        if settled > self.core.clock.now() {
            self.core.advance_time(settled);
        }
    }

    fn slots_available(&self) -> bool {
        self.core
            .max_steps
            .is_none_or(|limit| self.core.steps_made + self.in_flight < limit)
    }

    /// Routes a scheduled event to the target process's local heap when it lies
    /// within the current window, or to the global queue otherwise.
    fn route(&mut self, timed_event: TimedEvent) {
        match timed_event.event {
            Event::Fault(event) => {
                hint::cold_path();
                // Do not spawn faults.
                // This also leads to the fact faults will not be counted as steps.
                let invocation_time = timed_event.invocation_time;
                assert!(invocation_time <= self.core.clock.now());
                self.core.handle_fault_event(event);
                self.processed_time = self.processed_time.max(invocation_time);
                self.boundary_reached |= self.core.clock.now() >= self.core.deadline;
            }

            Event::Pid { .. } => {
                if let Some(event) = self.local.try_push(self.core.clock.now(), timed_event) {
                    self.core.event_queue.push(event);
                }
            }
        }
    }

    /// Moves events that entered the window from the global queue into local heaps.
    fn feed_local(&mut self) {
        let now = self.core.clock.now();
        let horizon = self.local.horizon(now);
        while !self.boundary_reached && self.core.next_fault_time().is_some_and(|time| time <= now)
        {
            let event = self
                .core
                .pop_event()
                .expect("fault at the current frontier");
            self.route(event);
        }
        while self
            .core
            .event_queue
            .peek()
            .is_some_and(|event| event.invocation_time <= horizon)
        {
            let event = self.core.event_queue.pop().unwrap();
            self.route(event);
        }
    }

    fn blocked_by_fault(&self, time: Jiffies) -> bool {
        self.core
            .next_fault_time()
            .is_some_and(|fault| fault <= time)
    }

    fn buffer_input(&mut self, pid: Pid, time: Jiffies, event: ProcessEvent) {
        let queue = &mut self.pending[pid];
        if queue.back().is_none_or(|(arrival, _)| *arrival <= time) {
            queue.push_back((time, event));
        } else {
            let index = queue.partition_point(|(arrival, _)| *arrival <= time);
            queue.insert(index, (time, event));
        }
        self.buffered.insert(pid);
    }

    fn spawn_poll(&mut self, pid: Pid, time: Jiffies, wakes: WakeBatch) {
        assert!(!self.busy.contains(pid) && self.alive[pid] && self.slots_available());
        let time = time.max(self.last_time[pid]);
        let mut inputs = InputBatch::new();
        while self.pending[pid]
            .front()
            .is_some_and(|(arrival, _)| *arrival <= time)
        {
            inputs.push(self.pending[pid].pop_front().unwrap().1);
        }
        if self.pending[pid].is_empty() {
            self.buffered.remove(pid);
        }
        let id = (time, unique_id());
        self.runnable[pid] = false;
        self.last_time[pid] = time;
        self.busy.insert(pid);
        self.in_flight += 1;
        self.dispatch_cursor = pid + 1;
        self.on_execution.push(Reverse(id));
        self.processed_time = self.processed_time.max(time);
        self.workers.spawn_poll(id, pid, inputs, wakes);
    }

    fn next_pid_time(&mut self, pid: Pid) -> Option<Jiffies> {
        self.prune_pid(pid);
        let queued = self.local[pid].peek().map(|event| event.time);
        queued.into_iter().chain(self.ready_input_time(pid)).min()
    }

    /// Spawns at most one task for the given process, keeping its events sequential.
    /// Returns whether a task was spawned.
    fn dispatch(&mut self, pid: Pid, time: Jiffies) -> bool {
        if self.ready_input_time(pid) == Some(time) {
            self.spawn_poll(pid, time, WakeBatch::new());
        } else {
            let pending = self.local.pop(pid).expect("selected event is queued");
            self.processed_time = self.processed_time.max(time);
            match self.core.handle_pid_event(time, pid, pending.event) {
                HandleOutcome::Ready(event) => match event {
                    PidEvent::Message {
                        source, message, ..
                    } => {
                        let event = ProcessEvent::Message {
                            from: source,
                            message,
                        };
                        let accepted = self.accepts(pid, &event);
                        self.buffer_input(pid, time, event);
                        if accepted {
                            self.spawn_poll(pid, time, WakeBatch::new());
                        }
                    }
                    PidEvent::Timer { id } => {
                        let event = ProcessEvent::Timer { id };
                        let accepted = self.accepts(pid, &event);
                        self.buffer_input(pid, time, event);
                        if accepted {
                            self.spawn_poll(pid, time, WakeBatch::new());
                        }
                    }
                    PidEvent::Wake { token } => {
                        self.waits[pid]
                            .sleeps
                            .iter_mut()
                            .find(|wait| wait.token == token)
                            .unwrap()
                            .ready = true;
                        self.spawn_poll(pid, time, WakeBatch::from_slice(&[token]));
                    }
                    PidEvent::Start | PidEvent::Runnable => {
                        self.spawn_poll(pid, time, WakeBatch::new())
                    }
                },
                HandleOutcome::Deferred(event) => self.route(event),
                HandleOutcome::Discarded => {}
            }
        }
        self.boundary_reached |= self.core.clock.now() >= self.core.deadline;
        self.busy.contains(pid)
    }

    fn dispatch_all(&mut self) {
        let now = self.core.clock.now();
        let horizon = self.local.horizon(now);
        if self.core.max_steps.is_none()
            && horizon < self.core.deadline
            && !self.blocked_by_fault(horizon)
        {
            for word in 0..self.busy.words.len() {
                let candidates = (self.local.nonempty.words[word] | self.buffered.words[word])
                    & !self.busy.words[word];
                for pid in pids_in_word(word, candidates) {
                    while let Some(time) = self.next_pid_time(pid) {
                        if time > horizon || self.dispatch(pid, time) {
                            break;
                        }
                    }
                }
            }
            return;
        }
        let first_pid = if self.core.max_steps.is_some() {
            self.dispatch_cursor
        } else {
            0
        };
        let mut ready = std::mem::take(&mut self.ready).into_vec();
        for word in 0..self.busy.words.len() {
            let candidates = (self.local.nonempty.words[word] | self.buffered.words[word])
                & !self.busy.words[word];
            for pid in pids_in_word(word, candidates) {
                if let Some(time) = self.next_pid_time(pid) {
                    ready.push(Reverse((time, pid.wrapping_sub(first_pid))));
                }
            }
        }
        let mut ready = BinaryHeap::from(ready);
        while let Some(Reverse((time, rank))) = ready.pop() {
            if self.boundary_reached
                || !self.slots_available()
                || time > horizon
                || (time >= self.core.deadline && time > now)
                || self.blocked_by_fault(time)
            {
                break;
            }
            let pid = first_pid.wrapping_add(rank);
            if !self.dispatch(pid, time)
                && let Some(next) = self.next_pid_time(pid)
            {
                ready.push(Reverse((next, rank)));
            }
        }
        ready.clear();
        self.ready = ready;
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
        let deadline = self.core.sub_deadline(sub_budget);
        self.run(None, deadline)
    }
}

impl ScalableRunner {
    fn run(&mut self, max_steps: Option<usize>, deadline: Jiffies) -> CompleteStatus {
        crate::services::setup_services(self.core.services.clone());
        self.ensure_started();
        let status = self.coordinate(max_steps, deadline);
        self.join_workers();
        self.settle_clock();
        if matches!(status, CompleteStatus::NoMoreEvents { .. }) {
            return status;
        }
        self.core
            .check_deadline()
            .unwrap_or(CompleteStatus::Completed {
                steps: self.core.steps_made,
            })
    }

    fn coordinate(&mut self, max_steps: Option<usize>, deadline: Jiffies) -> CompleteStatus {
        self.suspended = false;
        self.boundary_reached = false;
        self.core.steps_made = 0;
        self.core.max_steps = max_steps;
        self.core.deadline = deadline;
        self.try_advance(); // May be this is not the first coordinate call. (suspended from previous run before try_advance())
        loop {
            if let Some(status) = self.core.check_deadline() {
                return status;
            }
            if !self.slots_available() {
                return CompleteStatus::Completed {
                    steps: self.core.steps_made,
                };
            }
            if self.in_flight == 0 {
                self.prune();
                if self.next_time().is_none() {
                    return CompleteStatus::NoMoreEvents {
                        steps: self.core.steps_made,
                    };
                }
                self.try_advance();
                continue;
            }
            let result = self
                .workers
                .next_result()
                .expect("unexpected worker disconnection");
            self.ingest(result);
            while let Some(result) = self.workers.try_next_result() {
                self.ingest(result);
            }
            self.try_advance();
        }
    }

    fn ingest(&mut self, task_result: TaskResult) {
        trace!("ingesting task result:\n{:#?}", task_result);
        let source = task_result.pid;
        assert!(self.busy.contains(source));
        self.on_execution.remove(Reverse(task_result.id));
        self.busy.remove(source);
        self.in_flight -= 1;
        self.core.steps_made += 1;
        let outcome = task_result.outcome;
        self.last_time[source] = outcome.time;
        self.processed_time = self.processed_time.max(outcome.time);
        self.alive[source] = !outcome.terminated;
        let now = self.core.clock.now();
        for effect in outcome.effects {
            self.core
                .resolve_event(outcome.time, source, effect, &mut |event| {
                    self.local.try_push(now, event)
                });
        }
        if outcome.terminated {
            self.local.clear(source);
            self.pending[source].clear();
            self.buffered.remove(source);
            self.runnable[source] = false;
        } else {
            for sleep in &outcome.waits.sleeps {
                if sleep.new && !sleep.ready {
                    self.route(PidEvent::Wake { token: sleep.token }.at(source, sleep.deadline));
                }
            }
            if outcome.self_wake && !self.runnable[source] {
                self.runnable[source] = true;
                self.route(PidEvent::Runnable.at(source, outcome.time));
            }
        }
        self.waits[source] = outcome.waits;
    }

    fn try_advance(&mut self) {
        if self.suspended
            || self.boundary_reached
            || !self.slots_available()
            || self.core.check_deadline().is_some()
        {
            return;
        }
        self.try_move_window();
        self.feed_local();
        self.dispatch_all();
    }

    fn try_move_window(&mut self) {
        let now = self.core.clock.now();
        let mut next = None;
        if let Some(Reverse((time, _))) = self.on_execution.peek() {
            if *time <= now {
                return;
            }
            next = Some(*time);
        }
        self.prune_global();
        if let Some(event) = self.core.peek_event() {
            if event.invocation_time <= now {
                return;
            }
            next = Some(next.map_or(event.invocation_time, |n| n.min(event.invocation_time)));
        }
        for word in 0..self.local.nonempty.words.len() {
            for pid in pids_in_word(word, self.local.nonempty.words[word]) {
                self.prune_pid(pid);
                if let Some(event) = self.local[pid].peek() {
                    if event.time <= now {
                        return;
                    }
                    next = Some(next.map_or(event.time, |n| n.min(event.time)));
                }
            }
        }
        for pid in self.buffered.pids() {
            if let Some(time) = self.ready_input_time(pid) {
                if time <= now {
                    return;
                }
                next = Some(next.map_or(time, |n| n.min(time)));
            }
        }
        let Some(next) = next else {
            return;
        };
        let next = self.core.slice_time(next);
        if next > now {
            self.core.advance_time(next);
        }
    }

    fn join_workers(&mut self) {
        // Suspend dispatching but keep ingesting so in-flight events are not lost
        // and can be resumed by the next run call.
        self.suspended = true;
        while self.in_flight != 0 {
            let result = self
                .workers
                .next_result()
                .expect("unexpected worker disconnection");
            self.ingest(result);
        }
        assert!(self.on_execution.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use std::cmp::Reverse;

    use crate::{
        Jiffies, LatencyDistribution, Pid, Process, ProcessContext, ProcessEvent, Runner, Seed,
        SimulationBuilder, ThreadNumber, TimerId,
        events::{Event, PidEvent, TimedEvent},
        services::kv,
    };

    const FIRINGS: &str = "in_window_timer_firings";

    #[derive(Default)]
    struct DelayedTimer {
        scheduled: Option<TimerId>,
    }

    impl Process for DelayedTimer {
        async fn run(mut self, ctx: ProcessContext) {
            let delay = if ctx.pid() == 0 {
                Jiffies(9)
            } else {
                Jiffies(15)
            };
            self.scheduled = Some(ctx.schedule_timer_after(delay));
            loop {
                if let ProcessEvent::Timer { id } = ctx.next_event().await {
                    ctx.kv_modify::<Vec<(Pid, Jiffies)>>(FIRINGS, |firings| {
                        firings.push((ctx.pid(), ctx.now()));
                    });
                    // pid 0 schedules a follow-up timer one jiffy later: it lies inside
                    // the safe window and must not be lost.
                    if ctx.pid() == 0 && self.scheduled == Some(id) {
                        self.scheduled = None;
                        ctx.schedule_timer_after(Jiffies(1));
                    }
                }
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
        par.core.event_queue.push(TimedEvent {
            invocation_time: Jiffies(10),
            event: Event::Pid {
                pid: 0,
                event: PidEvent::Timer { id: 1 },
            },
        });

        par.try_move_window();
        assert_eq!(par.core.clock.now(), Jiffies(10));

        par.feed_local();
        assert!(par.core.event_queue.is_empty());
        assert!(par.local.pop(0).is_some());
        assert!(par.local[0].is_empty());
    }
    #[derive(Default)]
    struct CountTurns;

    impl Process for CountTurns {
        async fn run(self, ctx: ProcessContext) {
            for turn in 0..4 {
                ctx.kv_modify::<usize>("completed_turns", |count| *count += 1);
                if turn != 3 {
                    ctx.sleep(Jiffies(0)).await;
                }
            }
        }
    }

    #[test]
    fn reserved_step_limits_include_every_drained_poll() {
        for workers in [1, 2, 3] {
            let mut sim = SimulationBuilder::new()
                .add_to_pool::<CountTurns>("pool", 7)
                .default_latency(LatencyDistribution::Constant { value: Jiffies(1) })
                .time_budget(Jiffies(100))
                .par_sched(ThreadNumber::Specific(workers))
                .build();
            kv::set("completed_turns", 0usize);
            assert_eq!(sim.run_steps(0).steps(), 0);
            assert_eq!(kv::get::<usize>("completed_turns"), 0);
            let mut total = 0;
            for limit in [1, 2, 3, 1, 5, 4, 2, 3, 4, 3, 1] {
                let status = sim.run_steps(limit);
                assert!(status.steps() <= limit);
                total += status.steps();
                assert_eq!(kv::get::<usize>("completed_turns"), total);
                let Runner::Par(par) = &mut sim else {
                    unreachable!()
                };
                assert_eq!(par.in_flight, 0);
                assert!(par.busy.pids().next().is_none());
                assert!(par.on_execution.is_empty());
                assert!(par.workers.try_next_result().is_none());
            }
            total += sim.run_full_budget().steps();
            assert_eq!(total, 28);
            assert_eq!(kv::get::<usize>("completed_turns"), 28);
        }
    }

    type DropRecords =
        std::sync::Arc<std::sync::Mutex<Vec<(Pid, std::thread::ThreadId, std::thread::ThreadId)>>>;

    struct OwnerDrop {
        pid: Pid,
        owner: std::thread::ThreadId,
        records: DropRecords,
    }

    impl Drop for OwnerDrop {
        fn drop(&mut self) {
            self.records
                .lock()
                .unwrap()
                .push((self.pid, self.owner, std::thread::current().id()));
        }
    }

    #[derive(Default)]
    struct SuspendedOwner;

    impl Process for SuspendedOwner {
        async fn run(self, ctx: ProcessContext) {
            let _guard = OwnerDrop {
                pid: ctx.pid(),
                owner: std::thread::current().id(),
                records: ctx.kv_get("drop_records"),
            };
            let local = std::rc::Rc::new(7);
            ctx.sleep(Jiffies(10_000)).await;
            assert_eq!(*local, 7);
        }
    }

    #[test]
    fn suspended_futures_are_destroyed_on_their_owning_worker() {
        for workers in [1, 2, 3] {
            let records: DropRecords = Default::default();
            let mut sim = SimulationBuilder::new()
                .add_to_pool::<SuspendedOwner>("pool", 7)
                .default_latency(LatencyDistribution::Constant { value: Jiffies(1) })
                .time_budget(Jiffies(100))
                .par_sched(ThreadNumber::Specific(workers))
                .build();
            kv::set("drop_records", records.clone());
            assert_eq!(sim.run_steps(7).steps(), 7);
            assert!(records.lock().unwrap().is_empty());
            drop(sim);
            let mut actual = records.lock().unwrap().clone();
            actual.sort_by_key(|record| record.0);
            assert_eq!(
                actual.iter().map(|record| record.0).collect::<Vec<_>>(),
                (0..7).collect::<Vec<_>>()
            );
            for (_, owner, dropped) in actual {
                assert_eq!(owner, dropped);
                assert_ne!(owner, std::thread::current().id());
            }
        }
    }

    struct FailingConstructor;
    impl Default for FailingConstructor {
        fn default() -> Self {
            panic!("parallel constructor failure")
        }
    }
    impl Process for FailingConstructor {
        async fn run(self, _ctx: ProcessContext) {}
    }

    #[test]
    #[should_panic(expected = "parallel constructor failure")]
    fn constructor_failure_releases_the_readiness_barrier() {
        let mut sim = SimulationBuilder::new()
            .add_to_pool::<FailingConstructor>("pool", 1)
            .default_latency(LatencyDistribution::Constant { value: Jiffies(1) })
            .par_sched(ThreadNumber::Specific(2))
            .build();
        sim.run_full_budget();
    }

    type CausalGate = (
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    );

    #[derive(Debug)]
    struct CausalMessage;
    impl crate::Message for CausalMessage {}

    #[derive(Default)]
    struct ZeroLatency;
    impl Process for ZeroLatency {
        async fn run(self, ctx: ProcessContext) {
            if ctx.pid() == 0 {
                ctx.sleep(Jiffies(1)).await;
                let (entered, release): CausalGate = ctx.kv_get("causal_gate");
                entered.store(true, std::sync::atomic::Ordering::Release);
                while !release.load(std::sync::atomic::Ordering::Acquire) {
                    std::thread::yield_now();
                }
                ctx.send(1, CausalMessage);
            } else {
                let timer = ctx.schedule_timer_after(Jiffies(2));
                for _ in 0..2 {
                    let kind = match ctx.next_event().await {
                        ProcessEvent::Message { from, message } => {
                            assert_eq!(from, 0);
                            assert!(message.is::<CausalMessage>());
                            0usize
                        }
                        ProcessEvent::Timer { id } => {
                            assert_eq!(id, timer);
                            1usize
                        }
                    };
                    ctx.kv_modify::<Vec<(usize, Jiffies)>>("causal_order", |order| {
                        order.push((kind, ctx.now()))
                    });
                }
            }
        }
    }

    #[test]
    fn zero_latency_waits_for_earlier_poll_before_later_local_event() {
        let mut sim = SimulationBuilder::new()
            .add_to_pool::<ZeroLatency>("pool", 2)
            .default_latency(LatencyDistribution::Bernoulli {
                p: 0.5,
                value: Jiffies(0),
            })
            .time_budget(Jiffies(100))
            .par_sched(ThreadNumber::Specific(2))
            .build();
        let gate: CausalGate = Default::default();
        kv::set("causal_gate", gate.clone());
        kv::set("causal_order", Vec::<(usize, Jiffies)>::new());
        assert_eq!(sim.run_steps(2).steps(), 2);
        let Runner::Par(par) = &mut sim else {
            unreachable!()
        };
        assert_eq!(par.local.window, Jiffies(0));
        let mut moved = 0;
        let mut queued = std::mem::take(&mut par.core.event_queue);
        while let Some(event) = queued.pop() {
            match event {
                TimedEvent {
                    invocation_time,
                    event:
                        Event::Pid {
                            pid: 1,
                            event: PidEvent::Timer { id },
                        },
                } => {
                    par.local.push(1, invocation_time, PidEvent::Timer { id });
                    moved += 1;
                }
                event => par.core.event_queue.push(event),
            }
        }
        assert_eq!(moved, 1);
        let release_on_exit = gate.1.clone();
        let controller = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while !gate.0.load(std::sync::atomic::Ordering::Acquire) {
                if std::time::Instant::now() >= deadline {
                    gate.1.store(true, std::sync::atomic::Ordering::Release);
                    return false;
                }
                std::thread::yield_now();
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            gate.1.store(true, std::sync::atomic::Ordering::Release);
            true
        });
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sim.run_full_budget()));
        release_on_exit.store(true, std::sync::atomic::Ordering::Release);
        assert!(controller.join().unwrap());
        assert_eq!(
            result.unwrap(),
            crate::CompleteStatus::NoMoreEvents { steps: 3 }
        );
        assert_eq!(
            kv::get::<Vec<(usize, Jiffies)>>("causal_order"),
            vec![(0, Jiffies(1)), (1, Jiffies(2))]
        );
    }

    #[derive(Default)]
    struct PositiveWindow;
    impl Process for PositiveWindow {
        async fn run(self, ctx: ProcessContext) {
            let (advanced, release): CausalGate = ctx.kv_get("positive_gate");
            if ctx.pid() == 0 {
                while !release.load(std::sync::atomic::Ordering::Acquire) {
                    std::thread::yield_now();
                }
            } else {
                ctx.sleep(Jiffies(1)).await;
                advanced.store(true, std::sync::atomic::Ordering::Release);
            }
        }
    }

    #[test]
    fn positive_safe_window_dispatches_independent_later_poll() {
        let mut sim = SimulationBuilder::new()
            .add_to_pool::<PositiveWindow>("pool", 2)
            .default_latency(LatencyDistribution::Constant { value: Jiffies(10) })
            .time_budget(Jiffies(100))
            .par_sched(ThreadNumber::Specific(2))
            .build();
        let gate: CausalGate = Default::default();
        kv::set("positive_gate", gate.clone());
        let release_on_exit = gate.1.clone();
        let controller = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while !gate.0.load(std::sync::atomic::Ordering::Acquire) {
                if std::time::Instant::now() >= deadline {
                    gate.1.store(true, std::sync::atomic::Ordering::Release);
                    return false;
                }
                std::thread::yield_now();
            }
            gate.1.store(true, std::sync::atomic::Ordering::Release);
            true
        });
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sim.run_full_budget()));
        release_on_exit.store(true, std::sync::atomic::Ordering::Release);
        assert!(controller.join().unwrap());
        assert_eq!(
            result.unwrap(),
            crate::CompleteStatus::NoMoreEvents { steps: 3 }
        );
    }
}
