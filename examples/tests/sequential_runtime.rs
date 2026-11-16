use dscale::{services::kv, *};
use examples::{SOME_POOL, broadcast::BroadcastProcess, ring::Ring};

fn ring() -> Runner {
    SimulationBuilder::new()
        .add_to_pool::<Ring>(SOME_POOL, 100)
        .within_pool_latency(
            SOME_POOL,
            LatencyDistribution::Uniform {
                low: Jiffies(1),
                high: Jiffies(10),
            },
        )
        .time_budget(Jiffies(1_000_000))
        .seed(42)
        .seq_sched()
        .build()
}

#[test]
fn sequential_partial_steps_retain_original_total() {
    let mut runner = ring();
    kv::set("passes", 0usize);
    let mut steps = 0;
    loop {
        let status = runner.run_steps(1000);
        steps += status.steps();
        if !matches!(status, CompleteStatus::Completed { .. }) {
            break;
        }
    }
    assert_eq!(steps, 181784);
}

#[test]
fn sequential_partial_subbudget_retains_original_total() {
    let mut runner = ring();
    kv::set("passes", 0usize);
    let mut steps = 0;
    loop {
        let status = runner.run_sub_budget(Jiffies(100_000));
        steps += status.steps();
        if !matches!(status, CompleteStatus::Completed { .. }) {
            break;
        }
    }
    assert_eq!(steps, 181784);
}

#[test]
fn sequential_broken_link_retains_original_passes() {
    let mut runner = SimulationBuilder::new()
        .add_to_pool::<Ring>(SOME_POOL, 5)
        .within_pool_latency(
            SOME_POOL,
            LatencyDistribution::Uniform {
                low: Jiffies(1),
                high: Jiffies(10),
            },
        )
        .time_budget(Jiffies(1000))
        .seed(5)
        .seq_sched()
        .break_link(Jiffies(0), Jiffies(1000), 2, 3)
        .build();
    kv::set("passes", 0usize);
    runner.run_full_budget();
    assert_eq!(kv::get::<usize>("passes"), 3);
}

#[test]
fn sequential_isolation_retains_original_steps_and_receipts() {
    let mut runner = SimulationBuilder::new()
        .add_to_pool::<BroadcastProcess>(SOME_POOL, 5)
        .within_pool_latency(
            SOME_POOL,
            LatencyDistribution::Uniform {
                low: Jiffies(1),
                high: Jiffies(10),
            },
        )
        .time_budget(Jiffies(10_000))
        .seed(123)
        .seq_sched()
        .isolate(Jiffies(0), Jiffies(9000), 0)
        .build();
    kv::set("broadcast_received", 0usize);
    assert_eq!(
        runner.run_full_budget(),
        CompleteStatus::TimeBudgetExhausted { steps: 155 }
    );
    assert_eq!(kv::get::<usize>("broadcast_received"), 50);
}
