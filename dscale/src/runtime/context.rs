use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    future::{Future, poll_fn},
    pin::pin,
    rc::Rc,
    sync::Arc,
    task::{Poll, Waker},
};

use crate::{
    GLOBAL_POOL, Jiffies, Message, MessagePtr, Pid, Seed, TimerId,
    events::{CompactEvent, Destination},
    random::Randomizer,
    services::Services,
};

use super::waits::{Receive, Sleep};

#[derive(Debug)]
pub enum ProcessEvent {
    Message { from: Pid, message: MessagePtr },
    Timer { id: TimerId },
}

#[derive(Clone)]
pub(super) struct StateHandle {
    state: Rc<ProcessState>,
    executor: Rc<ExecutorState>,
}

impl StateHandle {
    pub fn state(&self) -> &ProcessState {
        &self.state
    }
    pub fn executor(&self) -> &ExecutorState {
        &self.executor
    }
}

#[derive(Clone)]
pub struct ProcessContext {
    handle: StateHandle,
    pid: Pid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConsumerKind {
    Message,
    Event,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Consumer {
    Idle,
    Waiting(ConsumerKind),
    Terminated,
}

impl Consumer {
    pub fn kind(self) -> Option<ConsumerKind> {
        match self {
            Self::Waiting(kind) => Some(kind),
            Self::Idle | Self::Terminated => None,
        }
    }
}

pub(super) struct SleepRegistration {
    pub token: u64,
    pub deadline: Jiffies,
    pub ready: bool,
    pub announced: bool,
    pub waker: Option<Waker>,
}

pub(crate) struct ExecutorState {
    pub(super) services: Arc<Services>,
    random: RefCell<Randomizer>,

    pub(crate) effects: RefCell<Vec<CompactEvent>>,
}

impl ExecutorState {
    pub fn new(services: Arc<Services>, seed: Seed) -> Self {
        Self {
            services,
            random: RefCell::new(Randomizer::new(seed)),
            effects: RefCell::new(Vec::with_capacity(2)),
        }
    }
}

pub(super) struct ColdState {
    pub signal: Arc<super::WakeSignal>,
    pub waker: Waker,
    pub pid: Pid,
    pub seed: Seed,
    generation: Cell<u64>,
    rest: RefCell<VecDeque<ProcessEvent>>,
    pub consumer_waker: Cell<Option<Waker>>,
    pub sleeps: RefCell<Vec<SleepRegistration>>,
}

pub(super) struct ProcessState {
    first: Cell<Option<ProcessEvent>>,
    pub now: Cell<Jiffies>,
    pub consumer: Cell<Consumer>,
    pub cold: Box<ColdState>,
    flags: Cell<u8>,
}

pub(super) struct ActiveGuard<'a>(&'a ProcessState);

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        self.0.deactivate();
    }
}

impl ProcessState {
    const FIRST: u8 = 3;
    const MESSAGE: u8 = 1;
    const TIMER: u8 = 2;
    const QUEUED: u8 = 4;
    const SLEEPS: u8 = 8;
    const CUSTOM: u8 = 16;
    const RUNNABLE: u8 = 32;
    const ACTIVE: u8 = 64;

    #[inline(always)]
    pub fn assert_active(&self) {
        assert!(
            self.flags.get() & Self::ACTIVE != 0,
            "process context used outside its active activation"
        );
    }

    pub fn activate(&self) -> ActiveGuard<'_> {
        assert!(
            self.flags.get() & Self::ACTIVE == 0,
            "process already active"
        );
        assert!(
            self.consumer.get() != Consumer::Terminated,
            "process terminated"
        );
        self.set_flag(Self::ACTIVE, true);
        self.cold
            .signal
            .active
            .store(true, std::sync::atomic::Ordering::Relaxed);
        ActiveGuard(self)
    }

    pub fn deactivate(&self) {
        self.set_flag(Self::ACTIVE, false);
        self.cold
            .signal
            .active
            .store(false, std::sync::atomic::Ordering::Relaxed);
    }

    fn set_flag(&self, bit: u8, value: bool) {
        let flags = self.flags.get();
        self.flags
            .set(if value { flags | bit } else { flags & !bit });
    }

    fn set_first(&self, event: Option<ProcessEvent>) {
        let kind = match event.as_ref() {
            None => 0,
            Some(ProcessEvent::Message { .. }) => Self::MESSAGE,
            Some(ProcessEvent::Timer { .. }) => Self::TIMER,
        };
        self.flags.set((self.flags.get() & !Self::FIRST) | kind);
        self.first.set(event);
    }

    pub fn push_input(&self, event: ProcessEvent) {
        if self.flags.get() & Self::FIRST == 0 {
            self.set_first(Some(event));
        } else {
            self.push_queued(event);
        }
    }

    #[cold]
    fn push_queued(&self, event: ProcessEvent) {
        self.cold.rest.borrow_mut().push_back(event);
        self.set_flag(Self::QUEUED, true);
    }

    #[inline(always)]
    pub fn pop_input(&self, kind: ConsumerKind) -> Option<ProcessEvent> {
        let flags = self.flags.get();
        let first_kind = flags & Self::FIRST;
        if first_kind == 0 {
            return None;
        }
        if kind == ConsumerKind::Event || first_kind == Self::MESSAGE {
            let event = self.first.take();
            self.flags.set(flags & !Self::FIRST);
            if flags & Self::QUEUED != 0 {
                self.refill();
            }
            return event;
        }
        if flags & Self::QUEUED == 0 {
            None
        } else {
            self.pop_queued(kind)
        }
    }

    #[cold]
    fn refill(&self) {
        let event = {
            let mut rest = self.cold.rest.borrow_mut();
            let event = rest.pop_front();
            self.set_flag(Self::QUEUED, !rest.is_empty());
            event
        };
        self.set_first(event);
    }

    #[cold]
    fn pop_queued(&self, kind: ConsumerKind) -> Option<ProcessEvent> {
        let mut rest = self.cold.rest.borrow_mut();
        let position = rest.iter().position(|e| {
            kind == ConsumerKind::Event || matches!(e, ProcessEvent::Message { .. })
        })?;
        let event = rest.remove(position);
        self.set_flag(Self::QUEUED, !rest.is_empty());
        event
    }

    pub fn input_ready(&self, kind: ConsumerKind) -> bool {
        let flags = self.flags.get();
        match flags & Self::FIRST {
            0 => false,
            first if kind == ConsumerKind::Event || first == Self::MESSAGE => true,
            _ => {
                flags & Self::QUEUED != 0
                    && self
                        .cold
                        .rest
                        .borrow()
                        .iter()
                        .any(|e| matches!(e, ProcessEvent::Message { .. }))
            }
        }
    }

    pub fn clear_inputs(&self) {
        self.flags
            .set(self.flags.get() & !(Self::FIRST | Self::QUEUED));
        self.first.take();
        self.cold.rest.borrow_mut().clear();
    }

    pub fn extend_inputs(&self, events: impl IntoIterator<Item = ProcessEvent>) {
        for event in events {
            self.push_input(event);
        }
    }

    pub fn is_runnable(&self) -> bool {
        self.flags.get() & Self::RUNNABLE != 0
    }

    pub fn set_runnable(&self, value: bool) {
        self.set_flag(Self::RUNNABLE, value);
    }

    pub fn has_sleeps(&self) -> bool {
        self.flags.get() & Self::SLEEPS != 0
    }

    pub fn set_has_sleeps(&self, value: bool) {
        self.set_flag(Self::SLEEPS, value);
    }

    pub fn has_custom_waker(&self) -> bool {
        self.flags.get() & Self::CUSTOM != 0
    }

    pub fn clear_waker(&self) {
        if self.has_custom_waker() {
            self.drop_custom_waker();
        }
    }

    pub fn set_waker(&self, waker: &Waker, root: &Waker) {
        if waker.will_wake(root) {
            self.clear_waker();
        } else {
            self.store_custom_waker(waker);
        }
    }

    #[cold]
    fn drop_custom_waker(&self) {
        self.set_flag(Self::CUSTOM, false);
        self.cold.consumer_waker.take();
    }

    #[cold]
    fn store_custom_waker(&self, waker: &Waker) {
        let mut stored = self.cold.consumer_waker.take();
        match &mut stored {
            Some(stored) => stored.clone_from(waker),
            None => stored = Some(waker.clone()),
        }
        self.cold.consumer_waker.set(stored);
        self.set_flag(Self::CUSTOM, true);
    }

    fn new(pid: Pid, seed: Seed) -> Self {
        let signal = Arc::new(super::WakeSignal {
            owner: std::thread::current().id(),
            active: std::sync::atomic::AtomicBool::new(false),
            requested: std::sync::atomic::AtomicBool::new(false),
        });
        let waker = Waker::from(signal.clone());
        Self {
            first: Cell::new(None),
            now: Cell::new(Jiffies(0)),
            consumer: Cell::new(Consumer::Idle),
            flags: Cell::new(0),
            cold: Box::new(ColdState {
                signal,
                waker,
                pid,
                seed,
                generation: Cell::new(0),
                rest: RefCell::new(VecDeque::new()),
                consumer_waker: Cell::new(None),
                sleeps: RefCell::new(Vec::new()),
            }),
        }
    }

    pub fn token(&self) -> u64 {
        let token = self
            .cold
            .generation
            .get()
            .checked_add(1)
            .expect("wait generation exhausted");
        self.cold.generation.set(token);
        token
    }
}

impl ProcessContext {
    pub(super) fn new(pid: Pid, seed: Seed, executor: Rc<ExecutorState>) -> Self {
        let state = Rc::new(ProcessState::new(pid, seed));
        Self {
            handle: StateHandle { state, executor },
            pid,
        }
    }

    pub(super) fn handle(&self) -> &StateHandle {
        &self.handle
    }

    pub(super) fn state(&self) -> &ProcessState {
        self.handle.state()
    }

    pub fn pid(&self) -> Pid {
        self.pid
    }

    pub fn now(&self) -> Jiffies {
        self.state().now.get()
    }

    pub fn seed(&self) -> Seed {
        self.state().cold.seed
    }

    pub fn recv(&self) -> impl Future<Output = (Pid, MessagePtr)> + '_ {
        Receive::<true>::new(self.state(), &self.state().cold.waker)
    }

    pub fn next_event(&self) -> impl Future<Output = ProcessEvent> + '_ {
        Receive::<false>::new(self.state(), &self.state().cold.waker)
    }

    pub fn sleep(&self, delay: Jiffies) -> impl Future<Output = ()> + '_ {
        Sleep::new(self.state(), &self.state().cold.waker, delay)
    }

    pub async fn sleep_until(&self, deadline: Jiffies) {
        self.state().assert_active();
        let now = self.now();
        if deadline > now {
            self.sleep(deadline - now).await;
        }
    }

    pub async fn timeout<F: Future>(&self, delay: Jiffies, future: F) -> Option<F::Output> {
        let mut future = pin!(future);
        let mut sleep = pin!(self.sleep(delay));
        poll_fn(|cx| match future.as_mut().poll(cx) {
            Poll::Ready(output) => Poll::Ready(Some(output)),
            Poll::Pending => sleep.as_mut().poll(cx).map(|()| None),
        })
        .await
    }

    pub fn schedule_timer_after(&self, after: Jiffies) -> TimerId {
        self.state().assert_active();
        let id = self.unique_id();
        self.handle
            .executor
            .effects
            .borrow_mut()
            .push(CompactEvent::Timer {
                id,
                fire_after: after,
            });
        id
    }

    #[inline(always)]
    fn emit(&self, destination: Destination, message: impl Message + 'static) {
        self.state().assert_active();
        let message = MessagePtr::new(message);
        self.handle
            .executor
            .effects
            .borrow_mut()
            .push(CompactEvent::Message {
                destination,
                message,
            });
    }

    #[inline(always)]
    pub fn send(&self, pid: Pid, message: impl Message + 'static) {
        self.emit(Destination::Single(pid), message);
    }

    pub fn send_many(&self, pids: &[Pid], message: impl Message + 'static) {
        self.emit(Destination::Set(pids.into()), message);
    }

    pub fn send_other(&self, message: impl Message + 'static) {
        self.emit(Destination::Other, message);
    }

    pub fn broadcast(&self, message: impl Message + 'static) {
        self.broadcast_within_pool(GLOBAL_POOL, message);
    }

    pub fn broadcast_within_pool(&self, pool: &'static str, message: impl Message + 'static) {
        self.emit(Destination::Pool(pool), message);
    }

    #[inline(never)]
    pub fn list_pool(&self, pool: &str) -> Vec<Pid> {
        self.handle
            .executor
            .services
            .topology
            .list_pool(pool)
            .to_vec()
    }

    pub fn choose_from_pool(&self, pool: &str) -> Pid {
        self.state().assert_active();
        self.handle
            .executor
            .random
            .borrow_mut()
            .choose_from_slice(self.handle.executor.services.topology.list_pool(pool))
    }

    pub fn send_random(&self, message: impl Message + 'static) {
        self.send_random_from_pool(GLOBAL_POOL, message);
    }

    pub fn send_random_from_pool(&self, pool: &str, message: impl Message + 'static) {
        self.send(self.choose_from_pool(pool), message);
    }

    pub fn unique_id(&self) -> usize {
        self.handle.executor.services.unique_id()
    }

    pub fn kv_set<T: 'static + Send + Sync>(&self, key: &str, value: T) {
        self.handle.executor.services.kv_set(key, value);
    }

    pub fn kv_get<T: 'static + Clone + Send + Sync>(&self, key: &str) -> T {
        self.handle.executor.services.kv_get(key)
    }

    #[inline(always)]
    pub fn kv_modify<T: 'static + Send + Sync>(&self, key: &str, f: impl FnOnce(&mut T)) {
        self.handle.executor.services.kv_modify(key, f);
    }
}
