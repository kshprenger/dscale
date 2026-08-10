use dscale::*;
use examples::{SOME_POOL, ring::Ring};
use std::time::Duration;

// This simulaiton is intended to measure how much ram dscale will eat with a lot of procs.
fn main() {
    let _sim = SimulationBuilder::new()
        .add_pool::<Ring>(SOME_POOL, 10_000_000)
        .within_pool_latency(
            SOME_POOL,
            LatencyDistribution::Uniform {
                low: Jiffies(1),
                high: Jiffies(1),
            },
        )
        .par_sched(ThreadNumber::MatchCores)
        .seed(42)
        .build();

    std::thread::sleep(Duration::from_secs(5));
}
