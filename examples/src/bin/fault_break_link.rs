use dscale::{services::kv, *};
use examples::{SOME_POOL, ring::Ring};

fn main() {
    macro_rules! base_runner {
        () => {
            SimulationBuilder::default()
                .add_pool::<Ring>(SOME_POOL, 5)
                .vnic_bandwidth(BandwidthConfig::Unbounded)
                .within_pool_latency(
                    SOME_POOL,
                    Distr::Uniform {
                        low: Jiffies(1),
                        high: Jiffies(10),
                    },
                )
                .time_budget(Jiffies(1_000))
                .seed(5)
                // Split ring
                // only 2 passes succeess (3 send in total)
                .break_link(Jiffies(0), Jiffies(1000), 2, 3)
        };
    }

    run_sim(base_runner!().seq_sched().build());
    run_sim(base_runner!().par_sched(ThreadNumber::MatchCores).build());
}

fn run_sim(mut runner: Box<dyn SimulationRunner>) {
    kv::set::<usize>("passes", 0);

    runner.run_full_budget();

    let passes = kv::get::<usize>("passes");

    assert_eq!(passes, 3)
}
