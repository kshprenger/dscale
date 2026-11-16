use std::{
    future::{Future, poll_fn},
    pin::pin,
    task::Poll,
};

use crate::{
    CompleteStatus, Jiffies, LatencyDistribution, Message, Process, ProcessContext, ProcessEvent,
    Runner, SimulationBuilder, services::kv,
};

macro_rules! process {
    ($name:ident, $ctx:ident, $body:block) => {
        #[derive(Default)]
        struct $name;
        impl Process for $name {
            async fn run(self, $ctx: ProcessContext) $body
        }
    };
}

#[derive(Debug)]
struct Payload(usize);
impl Message for Payload {}

thread_local! {
    static TEST_WORKERS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

fn build<P: Process + Default>(count: usize, latency: usize) -> Runner {
    let builder = SimulationBuilder::new()
        .add_to_pool::<P>("pool", count)
        .default_latency(LatencyDistribution::Constant {
            value: Jiffies(latency),
        })
        .time_budget(Jiffies(100))
        .seed(41);
    match TEST_WORKERS.get() {
        Some(workers) => builder
            .par_sched(crate::ThreadNumber::Specific(workers))
            .build(),
        None => builder.seq_sched().build(),
    }
}

process!(Immediate, ctx, {
    ctx.kv_modify::<usize>("bodies", |n| *n += 1);
});

#[test]
fn zero_steps_startup_and_final_poll_count_once() {
    let mut sim = build::<Immediate>(1, 1);
    kv::set("bodies", 0usize);
    assert_eq!(sim.run_steps(0), CompleteStatus::Completed { steps: 0 });
    assert_eq!(kv::get::<usize>("bodies"), 0);
    assert_eq!(sim.run_steps(1), CompleteStatus::Completed { steps: 1 });
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 0 }
    );
    assert_eq!(kv::get::<usize>("bodies"), 1);
}

struct Persistent {
    value: usize,
}
impl Default for Persistent {
    fn default() -> Self {
        kv::modify::<usize>("constructors", |n| *n += 1);
        assert_eq!(kv::seed(), 41 + crate::pid() as u64);
        Self {
            value: kv::get("config"),
        }
    }
}
impl Process for Persistent {
    async fn run(mut self, ctx: ProcessContext) {
        assert_eq!(ctx.seed(), 41 + ctx.pid() as u64);
        let local = std::rc::Rc::new(7usize);
        for expected in [5, 10, 15] {
            ctx.sleep(Jiffies(5)).await;
            assert_eq!(ctx.now(), Jiffies(expected));
            self.value += *local;
            ctx.kv_set("value", self.value);
        }
    }
}

#[test]
fn state_and_non_send_locals_survive_step_and_subbudget_resume() {
    let mut sim = build::<Persistent>(1, 1);
    kv::set("constructors", 0usize);
    kv::set("config", 3usize);
    assert_eq!(sim.run_steps(1).steps(), 1);
    assert_eq!(sim.run_steps(1).steps(), 1);
    assert_eq!(kv::get::<usize>("value"), 10);
    assert_eq!(
        sim.run_sub_budget(Jiffies(5)),
        CompleteStatus::Completed { steps: 1 }
    );
    assert_eq!(kv::get::<usize>("value"), 17);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 1 }
    );
    assert_eq!(kv::get::<usize>("value"), 24);
    assert_eq!(kv::get::<usize>("constructors"), 1);
}

process!(Flush, ctx, {
    if ctx.pid() == 0 {
        ctx.send(1, Payload(11));
        assert_eq!(ctx.recv().await.1.as_type::<Payload>().0, 22);
        ctx.kv_set("done", true);
    } else {
        assert_eq!(ctx.recv().await.1.as_type::<Payload>().0, 11);
        ctx.send(0, Payload(22));
    }
});

#[test]
fn sends_flush_before_pending_and_after_ready() {
    let mut sim = build::<Flush>(2, 1);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 4 }
    );
    assert!(kv::get::<bool>("done"));
}

process!(Backlog, ctx, {
    if ctx.pid() == 0 {
        ctx.sleep(Jiffies(10)).await;
        for expected in [1, 2] {
            let (from, message) = ctx.recv().await;
            assert_eq!(from, 1);
            assert_eq!(message.as_type::<Payload>().0, expected);
            assert_eq!(ctx.now(), Jiffies(10));
        }
        ctx.send(1, Payload(3));
    } else {
        ctx.send(0, Payload(1));
        ctx.sleep(Jiffies(2)).await;
        ctx.send(0, Payload(2));
        assert_eq!(ctx.recv().await.1.as_type::<Payload>().0, 3);
        ctx.kv_set("reply_time", ctx.now());
    }
});

#[test]
fn sleep_buffers_inputs_and_reply_uses_resume_time() {
    let mut sim = build::<Backlog>(2, 3);
    assert_eq!(
        sim.run_sub_budget(Jiffies(4)),
        CompleteStatus::Completed { steps: 3 }
    );
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 2 }
    );
    assert_eq!(kv::get::<Jiffies>("reply_time"), Jiffies(13));
}

process!(Multiplex, ctx, {
    let timer = ctx.schedule_timer_after(Jiffies(1));
    ctx.send(ctx.pid(), Payload(4));
    assert_eq!(ctx.recv().await.1.as_type::<Payload>().0, 4);
    assert_eq!(ctx.now(), Jiffies(3));
    assert!(matches!(ctx.next_event().await, ProcessEvent::Timer { id } if id == timer));
    ctx.sleep(Jiffies(2)).await;
    ctx.kv_set("multiplex_time", ctx.now());
    ctx.next_event().await;
    panic!("internal sleep wake leaked into public events");
});

#[test]
fn receive_preserves_public_timers_and_internal_wakes_stay_private() {
    let mut sim = build::<Multiplex>(1, 3);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 3 }
    );
    assert_eq!(kv::get::<Jiffies>("multiplex_time"), Jiffies(5));
}

process!(ZeroSleep, ctx, {
    for _ in 0..3 {
        ctx.sleep(Jiffies(0)).await;
        assert_eq!(ctx.now(), Jiffies(0));
    }
});

#[test]
fn zero_sleep_yields_once_without_advancing_time() {
    let mut sim = build::<ZeroSleep>(1, 1);
    assert_eq!(sim.run_steps(2).steps(), 2);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 2 }
    );
}

process!(SelfWake, ctx, {
    let mut polls = 0usize;
    poll_fn(|cx| {
        polls += 1;
        if polls == 4 {
            return Poll::Ready(());
        }
        for _ in 0..10 {
            cx.waker().wake_by_ref();
        }
        Poll::Pending
    })
    .await;
    ctx.kv_set("polls", polls);
});

#[test]
fn self_wakes_coalesce_into_one_activation() {
    let mut sim = build::<SelfWake>(1, 1);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 4 }
    );
    assert_eq!(kv::get::<usize>("polls"), 4);
}

async fn receive_or_timeout(ctx: &ProcessContext, delay: usize) -> bool {
    let mut receive = pin!(ctx.recv());
    let mut timeout = pin!(ctx.sleep(Jiffies(delay)));
    poll_fn(|cx| {
        if receive.as_mut().poll(cx).is_ready() {
            return Poll::Ready(true);
        }
        if timeout.as_mut().poll(cx).is_ready() {
            return Poll::Ready(false);
        }
        Poll::Pending
    })
    .await
}

process!(ReceiveWinner, ctx, {
    ctx.send(ctx.pid(), Payload(1));
    assert!(receive_or_timeout(&ctx, 200).await);
    ctx.sleep(Jiffies(2)).await;
    assert_eq!(ctx.now(), Jiffies(3));
    ctx.recv().await;
});

#[test]
fn receive_winner_cancels_stale_sleep_and_replacement_deadline_is_independent() {
    let mut sim = build::<ReceiveWinner>(1, 1);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 3 }
    );
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 0 }
    );
}

process!(TimeoutWinner, ctx, {
    ctx.send(ctx.pid(), Payload(6));
    assert!(!receive_or_timeout(&ctx, 2).await);
    assert_eq!(ctx.recv().await.1.as_type::<Payload>().0, 6);
    assert_eq!(ctx.now(), Jiffies(5));
    ctx.kv_set("timeout_done", true);
});

#[test]
fn timeout_winner_drops_receive_without_losing_future_message() {
    let mut sim = build::<TimeoutWinner>(1, 5);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 3 }
    );
    assert!(kv::get::<bool>("timeout_done"));
}

process!(CancelWithinPoll, ctx, {
    drop(ctx.sleep(Jiffies(300)));
    {
        let mut sleep = pin!(ctx.sleep(Jiffies(200)));
        let mut receive = pin!(ctx.recv());
        poll_fn(|cx| {
            assert!(sleep.as_mut().poll(cx).is_pending());
            assert!(receive.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
    }
    ctx.recv().await;
});

#[test]
fn waits_created_and_cancelled_in_one_poll_do_not_keep_simulation_alive() {
    let mut sim = build::<CancelWithinPoll>(1, 1);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 1 }
    );
}

process!(TwoSleeps, ctx, {
    let mut first = pin!(ctx.sleep(Jiffies(2)));
    let mut second = pin!(ctx.sleep(Jiffies(5)));
    let mut first_done = false;
    poll_fn(|cx| {
        if !first_done && first.as_mut().poll(cx).is_ready() {
            assert_eq!(ctx.now(), Jiffies(2));
            first_done = true;
        }
        if second.as_mut().poll(cx).is_ready() {
            assert!(first_done);
            assert_eq!(ctx.now(), Jiffies(5));
            return Poll::Ready(());
        }
        Poll::Pending
    })
    .await;
});

#[test]
fn multiple_sleep_tokens_are_independent() {
    let mut sim = build::<TwoSleeps>(1, 1);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 3 }
    );
}

process!(RepolledSleep, ctx, {
    let mut sleep = pin!(ctx.sleep(Jiffies(10)));
    let mut polls = 0usize;
    poll_fn(|cx| {
        polls += 1;
        let result = sleep.as_mut().poll(cx);
        if polls < 3 {
            cx.waker().wake_by_ref();
        }
        result
    })
    .await;
    assert_eq!(polls, 4);
    assert_eq!(ctx.now(), Jiffies(10));
});

#[test]
fn repolling_sleep_does_not_duplicate_or_move_deadline() {
    let mut sim = build::<RepolledSleep>(1, 1);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 4 }
    );
}

process!(CompetingConsumers, ctx, {
    let mut first = pin!(ctx.recv());
    let mut second = pin!(ctx.next_event());
    poll_fn(|cx| {
        assert!(first.as_mut().poll(cx).is_pending());
        second.as_mut().poll(cx)
    })
    .await;
});

#[test]
#[should_panic(expected = "only one pending recv/next_event is permitted")]
fn competing_consumers_fail_clearly() {
    build::<CompetingConsumers>(1, 1).run_full_budget();
}

process!(Unsupported, _ctx, {
    std::future::pending::<()>().await;
});

#[test]
#[should_panic(expected = "Pending without a supported wait or self-wake")]
fn unsupported_pending_fails_clearly() {
    build::<Unsupported>(1, 1).run_full_budget();
}

process!(Terminating, ctx, {
    if ctx.pid() == 0 {
        ctx.send(1, Payload(1));
        ctx.kv_modify::<usize>("terminations", |n| *n += 1);
    } else {
        ctx.recv().await;
        ctx.send(0, Payload(2));
    }
});

#[test]
fn terminated_process_is_never_polled_for_later_inputs() {
    let mut sim = build::<Terminating>(2, 1);
    kv::set("terminations", 0usize);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 3 }
    );
    assert_eq!(kv::get::<usize>("terminations"), 1);
}

process!(IgnoredTimer, ctx, {
    ctx.schedule_timer_after(Jiffies(2));
    ctx.recv().await;
});

#[test]
fn ignored_timer_and_dormant_receive_quiesce() {
    let mut sim = build::<IgnoredTimer>(1, 1);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 1 }
    );
    assert_eq!(sim.run_steps(0), CompleteStatus::Completed { steps: 0 });
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 0 }
    );
}

process!(Boundary, ctx, {
    ctx.sleep(Jiffies(100)).await;
    ctx.kv_set("boundary", ctx.now());
    ctx.sleep(Jiffies(1)).await;
    panic!("total time budget did not pause execution");
});

#[test]
fn boundary_activation_counts_and_total_budget_takes_precedence() {
    let mut sim = build::<Boundary>(1, 1);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::TimeBudgetExhausted { steps: 2 }
    );
    assert_eq!(kv::get::<Jiffies>("boundary"), Jiffies(100));
    assert_eq!(
        sim.run_steps(0),
        CompleteStatus::TimeBudgetExhausted { steps: 0 }
    );
}

async fn gated_race(ctx: &ProcessContext, receive_first: bool) {
    ctx.send(ctx.pid(), Payload(9));
    let mut receive = pin!(ctx.recv());
    let mut timeout = pin!(ctx.sleep(Jiffies(5)));
    let mut gate = pin!(ctx.sleep(Jiffies(10)));
    let mut initialized = false;
    let received = poll_fn(|cx| {
        if !initialized {
            assert!(receive.as_mut().poll(cx).is_pending());
            assert!(timeout.as_mut().poll(cx).is_pending());
            initialized = true;
        }
        if gate.as_mut().poll(cx).is_pending() {
            return Poll::Pending;
        }
        if receive_first {
            let Poll::Ready((_, message)) = receive.as_mut().poll(cx) else {
                panic!("buffered receive was not ready");
            };
            assert_eq!(message.as_type::<Payload>().0, 9);
            Poll::Ready(true)
        } else {
            assert!(timeout.as_mut().poll(cx).is_ready());
            Poll::Ready(false)
        }
    })
    .await;
    assert_eq!(ctx.now(), Jiffies(10));
    assert_eq!(received, receive_first);
}

process!(ReceivePreference, ctx, {
    gated_race(&ctx, true).await;
    ctx.recv().await;
});

process!(TimeoutPreference, ctx, {
    gated_race(&ctx, false).await;
    assert_eq!(ctx.recv().await.1.as_type::<Payload>().0, 9);
    assert_eq!(ctx.now(), Jiffies(10));
});

#[test]
fn ready_flags_survive_other_wakes_and_combinator_poll_order_sets_preference() {
    {
        let mut sim = build::<ReceivePreference>(1, 3);
        assert_eq!(
            sim.run_full_budget(),
            CompleteStatus::NoMoreEvents { steps: 4 }
        );
    }
    {
        let mut sim = build::<TimeoutPreference>(1, 3);
        assert_eq!(
            sim.run_full_budget(),
            CompleteStatus::NoMoreEvents { steps: 4 }
        );
    }
}

struct ConstructorBarrier {
    seed: u64,
}
impl Default for ConstructorBarrier {
    fn default() -> Self {
        kv::modify::<usize>("constructed", |n| *n += 1);
        Self { seed: kv::seed() }
    }
}
impl Process for ConstructorBarrier {
    async fn run(self, ctx: ProcessContext) {
        assert_eq!(ctx.kv_get::<usize>("constructed"), 4);
        assert_eq!(self.seed, 41 + ctx.pid() as u64);
        ctx.kv_modify::<usize>("started", |n| *n += 1);
    }
}

#[test]
fn all_deferred_constructors_finish_before_any_startup_body() {
    let mut sim = build::<ConstructorBarrier>(4, 1);
    kv::set("constructed", 0usize);
    kv::set("started", 0usize);
    assert_eq!(sim.run_steps(0), CompleteStatus::Completed { steps: 0 });
    assert_eq!(kv::get::<usize>("constructed"), 4);
    assert_eq!(kv::get::<usize>("started"), 0);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 4 }
    );
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 0 }
    );
    assert_eq!(kv::get::<usize>("started"), 4);
}

process!(LocalInboxResume, ctx, {
    if ctx.pid() == 0 {
        ctx.sleep(Jiffies(10)).await;
        assert_eq!(ctx.recv().await.1.as_type::<Payload>().0, 1);
        ctx.sleep(Jiffies(2)).await;
        assert_eq!(ctx.recv().await.1.as_type::<Payload>().0, 2);
        assert_eq!(ctx.now(), Jiffies(12));
        ctx.kv_set("inbox_preserved", true);
    } else {
        ctx.send(0, Payload(1));
        ctx.sleep(Jiffies(2)).await;
        ctx.send(0, Payload(2));
    }
});

#[test]
fn unconsumed_local_inbox_survives_pause_and_later_sleep() {
    let mut sim = build::<LocalInboxResume>(2, 3);
    assert_eq!(sim.run_steps(4), CompleteStatus::Completed { steps: 4 });
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 1 }
    );
    assert!(kv::get::<bool>("inbox_preserved"));
}

struct NestedWake {
    notified: std::sync::Arc<std::sync::atomic::AtomicBool>,
    parent: std::task::Waker,
}

impl std::task::Wake for NestedWake {
    fn wake(self: std::sync::Arc<Self>) {
        self.notified
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.parent.wake_by_ref();
    }
}

async fn nested_notifications<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let notified = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    poll_fn(|cx| {
        if !notified.swap(false, std::sync::atomic::Ordering::Relaxed) {
            return Poll::Pending;
        }
        let waker = std::task::Waker::from(std::sync::Arc::new(NestedWake {
            notified: notified.clone(),
            parent: cx.waker().clone(),
        }));
        future
            .as_mut()
            .poll(&mut std::task::Context::from_waker(&waker))
    })
    .await
}

process!(NestedNotifications, ctx, {
    ctx.send(ctx.pid(), Payload(17));
    let (_, message) = nested_notifications(ctx.recv()).await;
    assert_eq!(message.as_type::<Payload>().0, 17);
    nested_notifications(ctx.sleep(Jiffies(3))).await;
    ctx.kv_set("nested_time", ctx.now());
});

#[test]
fn receive_and_sleep_notify_nested_wakers_before_polling() {
    let mut sim = build::<NestedNotifications>(1, 1);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 3 }
    );
    assert_eq!(kv::get::<Jiffies>("nested_time"), Jiffies(4));
}

process!(BatchSender, ctx, {
    let timer = ctx.schedule_timer_after(Jiffies(1));
    for value in 0..7 {
        ctx.send((ctx.pid() + 1) % 3, Payload(value));
    }
    ctx.sleep(Jiffies(2)).await;
    let mut values = Vec::new();
    for _ in 0..7 {
        let (from, message) = ctx.recv().await;
        assert_eq!(from, (ctx.pid() + 2) % 3);
        values.push(message.as_type::<Payload>().0);
        assert_eq!(ctx.now(), Jiffies(2));
    }
    values.sort_unstable();
    assert_eq!(values, (0..7).collect::<Vec<_>>());
    assert!(matches!(ctx.next_event().await, ProcessEvent::Timer { id } if id == timer));
    ctx.send(3, Payload(ctx.pid()));
});

process!(BatchObserver, ctx, {
    let mut completed = Vec::new();
    for _ in 0..3 {
        let (from, message) = ctx.recv().await;
        assert_eq!(message.as_type::<Payload>().0, from);
        assert_eq!(ctx.now(), Jiffies(3));
        completed.push(from);
    }
    completed.sort_unstable();
    ctx.kv_set("batch_completed", completed);
});

#[test]
fn reused_effect_buffer_and_overflow_inputs_keep_sources_payloads_and_timers() {
    let mut sim = SimulationBuilder::new()
        .add_to_pool::<BatchSender>("senders", 3)
        .add_to_pool::<BatchObserver>("observer", 1)
        .default_latency(LatencyDistribution::Constant { value: Jiffies(1) })
        .time_budget(Jiffies(100))
        .seed(41)
        .seq_sched()
        .build();
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 10 }
    );
    assert_eq!(kv::get::<Vec<usize>>("batch_completed"), vec![0, 1, 2]);
}

process!(PoolRoutes, ctx, {
    if ctx.pid() == 0 {
        for destination in 1..5 {
            ctx.send(destination, Payload(0));
        }
        let mut replies = Vec::new();
        for _ in 1..5 {
            let (from, message) = ctx.recv().await;
            assert_eq!(message.as_type::<Payload>().0, from);
            replies.push((from, ctx.now()));
        }
        replies.sort_unstable();
        ctx.kv_set("pool_replies", replies);
    } else {
        let (from, message) = ctx.recv().await;
        assert_eq!(from, 0);
        assert_eq!(message.as_type::<Payload>().0, 0);
        ctx.kv_modify::<Vec<(usize, Jiffies)>>("pool_arrivals", |arrivals| {
            arrivals.push((ctx.pid(), ctx.now()))
        });
        ctx.send(from, Payload(ctx.pid()));
    }
});

#[test]
fn dense_pool_routes_preserve_forward_and_reverse_latencies() {
    let mut sim = SimulationBuilder::new()
        .add_to_pool::<PoolRoutes>("a", 2)
        .add_to_pool::<PoolRoutes>("b", 1)
        .add_to_pool::<PoolRoutes>("c", 2)
        .within_pool_latency("a", LatencyDistribution::Constant { value: Jiffies(2) })
        .within_pool_latency("b", LatencyDistribution::Constant { value: Jiffies(3) })
        .within_pool_latency("c", LatencyDistribution::Constant { value: Jiffies(5) })
        .between_pool_latency(
            "a",
            "b",
            LatencyDistribution::Constant { value: Jiffies(7) },
        )
        .between_pool_latency(
            "a",
            "c",
            LatencyDistribution::Constant { value: Jiffies(11) },
        )
        .between_pool_latency(
            "b",
            "c",
            LatencyDistribution::Constant { value: Jiffies(13) },
        )
        .time_budget(Jiffies(100))
        .seed(41)
        .seq_sched()
        .build();
    kv::set("pool_arrivals", Vec::<(usize, Jiffies)>::new());
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 13 }
    );
    let mut arrivals = kv::get::<Vec<(usize, Jiffies)>>("pool_arrivals");
    arrivals.sort_unstable();
    assert_eq!(
        arrivals,
        vec![
            (1, Jiffies(2)),
            (2, Jiffies(7)),
            (3, Jiffies(11)),
            (4, Jiffies(11))
        ]
    );
    assert_eq!(
        kv::get::<Vec<(usize, Jiffies)>>("pool_replies"),
        vec![
            (1, Jiffies(4)),
            (2, Jiffies(14)),
            (3, Jiffies(22)),
            (4, Jiffies(22))
        ]
    );
}

process!(DropUnpolledReceive, ctx, {
    ctx.send(ctx.pid(), Payload(23));
    let mut receive = pin!(ctx.recv());
    let mut initialized = false;
    let (_, message) = poll_fn(|cx| {
        if !initialized {
            assert!(receive.as_mut().poll(cx).is_pending());
            drop(ctx.next_event());
            initialized = true;
            return Poll::Pending;
        }
        receive.as_mut().poll(cx)
    })
    .await;
    assert_eq!(message.as_type::<Payload>().0, 23);
});

#[test]
fn dropping_an_unpolled_receive_preserves_another_pending_registration() {
    let mut sim = build::<DropUnpolledReceive>(1, 1);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 2 }
    );
}

thread_local! {
    static RETAINED_CONTEXT: std::cell::RefCell<Option<ProcessContext>> = const { std::cell::RefCell::new(None) };
}

process!(RetainContext, ctx, {
    ctx.sleep(Jiffies(2)).await;
    RETAINED_CONTEXT.set(Some(ctx.clone()));
});

#[test]
fn cloned_context_keeps_process_metadata_alive_after_simulation_drop() {
    let mut sim = build::<RetainContext>(1, 1);
    assert_eq!(
        sim.run_full_budget(),
        CompleteStatus::NoMoreEvents { steps: 2 }
    );
    let ctx = RETAINED_CONTEXT.take().unwrap();
    drop(sim);
    assert_eq!(ctx.pid(), 0);
    assert_eq!(ctx.now(), Jiffies(2));
    assert_eq!(ctx.seed(), 41);
}

#[test]
fn parallel_runtime_contract_matrix() {
    for workers in [1, 2, 3] {
        TEST_WORKERS.set(Some(workers));
        zero_steps_startup_and_final_poll_count_once();
        state_and_non_send_locals_survive_step_and_subbudget_resume();
        sends_flush_before_pending_and_after_ready();
        sleep_buffers_inputs_and_reply_uses_resume_time();
        receive_preserves_public_timers_and_internal_wakes_stay_private();
        zero_sleep_yields_once_without_advancing_time();
        self_wakes_coalesce_into_one_activation();
        receive_winner_cancels_stale_sleep_and_replacement_deadline_is_independent();
        timeout_winner_drops_receive_without_losing_future_message();
        waits_created_and_cancelled_in_one_poll_do_not_keep_simulation_alive();
        multiple_sleep_tokens_are_independent();
        repolling_sleep_does_not_duplicate_or_move_deadline();
        terminated_process_is_never_polled_for_later_inputs();
        ignored_timer_and_dormant_receive_quiesce();
        boundary_activation_counts_and_total_budget_takes_precedence();
        ready_flags_survive_other_wakes_and_combinator_poll_order_sets_preference();
        all_deferred_constructors_finish_before_any_startup_body();
        unconsumed_local_inbox_survives_pause_and_later_sleep();
        receive_and_sleep_notify_nested_wakers_before_polling();
        dropping_an_unpolled_receive_preserves_another_pending_registration();
        TEST_WORKERS.set(None);
    }
}

#[test]
#[should_panic(expected = "Pending without a supported wait or self-wake")]
fn parallel_unsupported_pending_propagates_without_blocking_shutdown() {
    TEST_WORKERS.set(Some(2));
    build::<Unsupported>(1, 1).run_full_budget();
}

#[test]
#[should_panic(expected = "only one pending recv/next_event is permitted")]
fn parallel_competing_consumers_propagate_without_blocking_shutdown() {
    TEST_WORKERS.set(Some(2));
    build::<CompetingConsumers>(1, 1).run_full_budget();
}
