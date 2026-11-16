use std::{
    future::Future,
    pin::Pin,
    task::{Context, Poll},
};

use crate::{Jiffies, MessagePtr, Pid};

use super::context::{Consumer, ConsumerKind, ProcessEvent, ProcessState, SleepRegistration};

pub(super) struct Receive<'a, const MESSAGES_ONLY: bool> {
    state: &'a ProcessState,
    root: &'a std::task::Waker,
    registered: bool,
}

impl<'a, const MESSAGES_ONLY: bool> Receive<'a, MESSAGES_ONLY> {
    pub fn new(state: &'a ProcessState, root: &'a std::task::Waker) -> Self {
        Self {
            state,
            root,
            registered: false,
        }
    }

    #[inline(always)]
    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<ProcessEvent> {
        let state = self.state;
        state.assert_active();
        if !self.registered {
            match state.consumer.get() {
                Consumer::Idle => {}
                Consumer::Terminated => panic!("receive polled after process termination"),
                Consumer::Waiting(_) => {
                    panic!("only one pending recv/next_event is permitted per process")
                }
            }
        }
        let kind = if MESSAGES_ONLY {
            ConsumerKind::Message
        } else {
            ConsumerKind::Event
        };
        if let Some(event) = state.pop_input(kind) {
            if self.registered {
                state.clear_waker();
                state.consumer.set(Consumer::Idle);
                self.registered = false;
            }
            return Poll::Ready(event);
        }
        state.consumer.set(Consumer::Waiting(kind));
        self.registered = true;
        state.set_waker(cx.waker(), self.root);
        Poll::Pending
    }
}

impl Future for Receive<'_, false> {
    type Output = ProcessEvent;
    #[inline(always)]
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.get_mut().poll_event(cx)
    }
}

impl Future for Receive<'_, true> {
    type Output = (Pid, MessagePtr);
    #[inline(always)]
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.get_mut().poll_event(cx).map(|event| match event {
            ProcessEvent::Message { from, message } => (from, message),
            ProcessEvent::Timer { .. } => unreachable!(),
        })
    }
}

impl<const MESSAGES_ONLY: bool> Drop for Receive<'_, MESSAGES_ONLY> {
    #[inline(always)]
    fn drop(&mut self) {
        if self.registered && self.state.consumer.get() != Consumer::Terminated {
            self.state.consumer.set(Consumer::Idle);
            self.state.clear_waker();
        }
    }
}

pub(super) struct Sleep<'a> {
    state: &'a ProcessState,
    root: &'a std::task::Waker,
    delay: Jiffies,
    token: u64,
}

impl<'a> Sleep<'a> {
    pub fn new(state: &'a ProcessState, root: &'a std::task::Waker, delay: Jiffies) -> Self {
        Self {
            state,
            root,
            delay,
            token: 0,
        }
    }
}

impl Future for Sleep<'_> {
    type Output = ();

    #[inline(always)]
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = self.get_mut();
        this.state.assert_active();
        let mut sleeps = this.state.cold.sleeps.borrow_mut();
        assert!(
            this.state.consumer.get() != Consumer::Terminated,
            "sleep polled after process termination"
        );
        if this.token != 0 {
            let token = this.token;
            let position = sleeps
                .iter()
                .position(|s| s.token == token)
                .expect("sleep registration lost");
            let registration = &mut sleeps[position];
            if registration.ready {
                sleeps.remove(position);
                this.state.set_has_sleeps(!sleeps.is_empty());
                this.token = 0;
                return Poll::Ready(());
            }
            if cx.waker().will_wake(this.root) {
                registration.waker = None;
            } else if let Some(waker) = &mut registration.waker {
                waker.clone_from(cx.waker());
            } else {
                registration.waker = Some(cx.waker().clone());
            }
        } else {
            let token = this.state.token();
            let deadline = this.state.now.get() + this.delay;
            sleeps.push(SleepRegistration {
                token,
                deadline,
                ready: false,
                announced: false,
                waker: (!cx.waker().will_wake(this.root)).then(|| cx.waker().clone()),
            });
            this.state.set_has_sleeps(!sleeps.is_empty());
            this.token = token;
        }
        Poll::Pending
    }
}

impl Drop for Sleep<'_> {
    #[inline(always)]
    fn drop(&mut self) {
        if self.token != 0 {
            let token = self.token;
            let mut sleeps = self.state.cold.sleeps.borrow_mut();
            if let Some(position) = sleeps.iter().position(|s| s.token == token) {
                sleeps.remove(position);
                self.state.set_has_sleeps(!sleeps.is_empty());
            }
        }
    }
}
