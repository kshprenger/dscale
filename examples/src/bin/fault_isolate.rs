use dscale::{services::kv, *};
use examples::{SOME_POOL, broadcast::BroadcastProcess};

fn main() {
    macro_rules! base_runner {
        () => {
            SimulationBuilder::default()
                .add_pool::<BroadcastProcess>(SOME_POOL, 5)
                .vnic_bandwidth(BandwidthConfig::Unbounded)
                .within_pool_latency(
                    SOME_POOL,
                    Distr::Uniform {
                        low: Jiffies(1),
                        high: Jiffies(10),
                    },
                )
                .time_budget(Jiffies(10_000))
                .seed(123)
                // Isolate broadcaster
                .isolate(Jiffies(0), Jiffies(9000), 0)
        };
    }

    run_sim(base_runner!().seq_sched().build());
    run_sim(base_runner!().par_sched(ThreadNumber::MatchCores).build());
}

fn run_sim(mut runner: Box<dyn SimulationRunner>) {
    kv::set::<usize>("broadcast_received", 0);

    assert_eq!(
        runner.run_full_budget(),
        CompleteStatus::TimeBudgetExhausted { steps: 155 }
    );

    let received_count = kv::get::<usize>("broadcast_received");

    assert_eq!(received_count, 50)
}
