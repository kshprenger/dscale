pub(crate) mod context;
mod waits;

use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Wake, Waker},
    thread::{self, ThreadId},
};

use smallvec::SmallVec;

use crate::{
    Jiffies, Pid, Seed,
    events::compact::CompactEventBatch,
    process::{ProcessFactory, ProcessFuture},
    services::process_access,
};
pub(crate) use context::ExecutorState;
use context::{Consumer, ConsumerKind, ProcessEvent, ProcessState, StateHandle};

pub use context::ProcessContext;

pub(crate) type InputBatch = SmallVec<[ProcessEvent; 2]>;
pub(crate) type WakeBatch = SmallVec<[u64; 2]>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SleepSpec {
    pub token: u64,
    pub deadline: Jiffies,
    pub ready: bool,
    pub new: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct WaitSummary {
    pub consumer: Option<ConsumerKind>,
    pub sleeps: SmallVec<[SleepSpec; 1]>,
}

#[derive(Debug)]
pub(crate) struct PollOutcome {
    pub time: Jiffies,
    pub effects: CompactEventBatch,
    pub waits: WaitSummary,
    pub terminated: bool,
    pub self_wake: bool,
}

pub(crate) struct PollTurn {
    pub time: Jiffies,
    pub terminated: bool,
    pub self_wake: bool,
}

struct WakeSignal {
    owner: ThreadId,
    active: AtomicBool,
    requested: AtomicBool,
}

impl Wake for WakeSignal {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        assert_eq!(
            thread::current().id(),
            self.owner,
            "host-thread wakeups have no simulated timestamp"
        );
        assert!(
            self.active.load(Ordering::Relaxed),
            "process woken outside its active activation"
        );
        self.requested.store(true, Ordering::Relaxed);
    }
}

struct FinishGuard<'a>(&'a ProcessState);

impl Drop for FinishGuard<'_> {
    fn drop(&mut self) {
        let state = self.0;
        state.deactivate();
        state.consumer.set(Consumer::Terminated);
        state.clear_waker();
        state.cold.sleeps.borrow_mut().clear();
        state.set_has_sleeps(false);
        state.set_runnable(false);
        state.clear_inputs();
    }
}

pub(crate) struct ProcessSlot {
    handle: StateHandle,
    future: Option<ProcessFuture>,
}

impl ProcessSlot {
    pub fn new(pid: Pid, seed: Seed, executor: Rc<ExecutorState>, factory: ProcessFactory) -> Self {
        let ctx = ProcessContext::new(pid, seed, executor);
        let _scope = process_access::scope(pid, Jiffies(0));
        let handle = ctx.handle().clone();
        let future = factory(ctx);
        Self {
            handle,
            future: Some(future),
        }
    }

    pub fn is_runnable(&self) -> bool {
        self.handle.state().is_runnable()
    }

    pub fn set_runnable(&self, value: bool) {
        self.handle.state().set_runnable(value);
    }

    pub fn is_alive(&self) -> bool {
        self.future.is_some()
    }

    pub fn accepts(&self, event: &ProcessEvent) -> bool {
        match self.handle.state().consumer.get().kind() {
            Some(ConsumerKind::Event) => true,
            Some(ConsumerKind::Message) => matches!(event, ProcessEvent::Message { .. }),
            None => false,
        }
    }

    #[cold]
    pub fn live_sleep(&self, token: u64) -> bool {
        self.handle
            .state()
            .cold
            .sleeps
            .borrow()
            .iter()
            .any(|s| s.token == token && !s.ready)
    }

    pub fn poll_once(
        &mut self,
        time: Jiffies,
        inputs: impl IntoIterator<Item = ProcessEvent>,
        wakes: impl IntoIterator<Item = u64>,
    ) -> PollOutcome {
        self.enqueue(inputs);
        for token in wakes {
            self.notify_sleep(time, token);
        }
        let time = self.handle.state().now.get().max(time);
        let pid = self.handle.state().cold.pid;
        let turn = process_access::with_metadata(|metadata| self.poll_turn(pid, time, metadata));
        let outcome = PollOutcome {
            time: turn.time,
            effects: self
                .handle
                .executor()
                .effects
                .borrow_mut()
                .drain(..)
                .collect(),
            waits: self.wait_summary(),
            terminated: turn.terminated,
            self_wake: turn.self_wake,
        };
        debug_assert!(
            !outcome.terminated
                || (outcome.waits.consumer.is_none()
                    && outcome.waits.sleeps.is_empty()
                    && !outcome.self_wake)
        );
        outcome
    }

    pub fn enqueue(&self, inputs: impl IntoIterator<Item = ProcessEvent>) {
        self.handle.state().extend_inputs(inputs);
    }

    pub fn wake_sleep(&self, time: Jiffies, token: u64) {
        self.notify_sleep(time, token);
    }

    pub fn has_sleeps(&self) -> bool {
        self.handle.state().has_sleeps()
    }

    pub fn wait_summary(&self) -> WaitSummary {
        WaitSummary {
            consumer: self.handle.state().consumer.get().kind(),
            sleeps: if self.has_sleeps() {
                self.sleep_summary()
            } else {
                SmallVec::new()
            },
        }
    }

    #[inline(always)]
    pub fn poll_turn(
        &mut self,
        pid: Pid,
        time: Jiffies,
        metadata: &std::cell::Cell<process_access::ProcessAccess>,
    ) -> PollTurn {
        assert!(self.future.is_some(), "completed process polled again");
        let time = self.handle.state().now.get().max(time);
        self.handle.state().now.set(time);
        let _scope = process_access::scope_in(metadata, pid, time);
        let _active = self.handle.state().activate();
        if self.handle.state().has_custom_waker() {
            if let Some(waker) = self.handle.state().cold.consumer_waker.take() {
                Self::notify_consumer(self.handle.state(), waker);
            }
        }
        self.handle
            .state()
            .cold
            .signal
            .requested
            .store(false, Ordering::Relaxed);
        let terminated = self
            .future
            .as_mut()
            .unwrap()
            .as_mut()
            .poll(&mut Context::from_waker(&self.handle.state().cold.waker))
            .is_ready();
        if terminated {
            Self::finish(self.handle.state(), &mut self.future);
        }
        let self_wake = !terminated
            && self
                .handle
                .state()
                .cold
                .signal
                .requested
                .load(Ordering::Relaxed);
        assert!(
            terminated
                || self_wake
                || self.handle.state().consumer.get().kind().is_some()
                || (self.has_sleeps() && self.has_pending_sleep()),
            "process {pid} returned Pending without a supported wait or self-wake"
        );
        PollTurn {
            time,
            terminated,
            self_wake,
        }
    }

    #[cold]
    fn has_pending_sleep(&self) -> bool {
        self.handle
            .state()
            .cold
            .sleeps
            .borrow()
            .iter()
            .any(|s| !s.ready)
    }

    #[cold]
    fn notify_sleep(&self, time: Jiffies, token: u64) {
        let waker = {
            let mut sleeps = self.handle.state().cold.sleeps.borrow_mut();
            let Some(wait) = sleeps.iter_mut().find(|s| s.token == token && !s.ready) else {
                return;
            };
            assert!(time >= wait.deadline, "sleep awakened before deadline");
            wait.ready = true;
            wait.waker.clone()
        };
        if let Some(waker) = waker {
            let state = self.handle.state();
            let time = state.now.get().max(time);
            state.now.set(time);
            let _scope = process_access::scope(state.cold.pid, time);
            let _active = state.activate();
            waker.wake();
        }
    }

    #[cold]
    fn notify_consumer(state: &ProcessState, waker: Waker) {
        if state
            .consumer
            .get()
            .kind()
            .is_some_and(|kind| state.input_ready(kind))
        {
            let notification = waker.clone();
            state.cold.consumer_waker.set(Some(waker));
            notification.wake();
        } else {
            state.cold.consumer_waker.set(Some(waker));
        }
    }

    #[cold]
    fn sleep_summary(&self) -> SmallVec<[SleepSpec; 1]> {
        self.handle
            .state()
            .cold
            .sleeps
            .borrow_mut()
            .iter_mut()
            .map(|s| {
                let spec = SleepSpec {
                    token: s.token,
                    deadline: s.deadline,
                    ready: s.ready,
                    new: !s.announced,
                };
                s.announced = true;
                spec
            })
            .collect()
    }

    #[cold]
    fn finish(state: &ProcessState, future: &mut Option<ProcessFuture>) {
        let _cleanup = FinishGuard(state);
        future.take();
    }
}

impl Drop for ProcessSlot {
    fn drop(&mut self) {
        let (pid, now) = (self.handle.state().cold.pid, self.handle.state().now.get());
        let _scope = process_access::scope(pid, now);
        Self::finish(self.handle.state(), &mut self.future);
    }
}

#[cfg(test)]
mod tests;
