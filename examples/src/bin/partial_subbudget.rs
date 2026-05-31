use dscale::{ThreadNumber::MatchCores, log::info, services::kv, *};
use examples::{SOME_POOL, ring::Ring};

fn main() {
    macro_rules! base_runner {
        () => {
            SimulationBuilder::default()
                .add_pool::<Ring>(SOME_POOL, 100)
                .vnic_bandwidth(BandwidthConfig::Unbounded)
                .within_pool_latency(
                    SOME_POOL,
                    Distr::Uniform {
                        low: Jiffies(1),
                        high: Jiffies(10),
                    },
                )
                .time_budget(Jiffies(1_000_000))
                .seed(42)
        };
    }

    run_sim(base_runner!().seq_sched().build());
    run_sim(base_runner!().par_sched(MatchCores).build());
}

fn run_sim(mut runner: Box<dyn SimulationRunner>) {
    kv::set::<usize>("passes", 0);
    let chunk = Jiffies(100_000);
    let mut total_steps = 0;
    loop {
        let status = runner.run_sub_budget(chunk);
        total_steps += status.steps();
        info!(
            "status={status:?}, passes={}, total_steps={total_steps}",
            kv::get::<usize>("passes"),
        );
        match status {
            CompleteStatus::Completed { .. } => {}
            CompleteStatus::TimeBudgetExhausted { .. } | CompleteStatus::NoMoreEvents { .. } => {
                break;
            }
        }
    }
    assert_eq!(total_steps, 181784)
}
