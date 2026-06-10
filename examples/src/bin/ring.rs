use std::time::Instant;

use dscale::{services::kv, *};
use examples::{SOME_POOL, ring::Ring};

fn main() {
    let ring_size = 1000;

    let mut sim = SimulationBuilder::new()
        .add_pool::<Ring>(SOME_POOL, ring_size)
        .vnic_bandwidth(BandwidthConfig::Unbounded)
        .within_pool_latency(
            SOME_POOL,
            Distr::Uniform {
                low: Jiffies(1),
                high: Jiffies(10),
            },
        )
        .time_budget(Jiffies(100_000_000))
        .seq_sched()
        .seed(5)
        .name("ring simulation")
        .build();

    kv::set::<usize>("passes", 0);

    let start = Instant::now();
    sim.run_full_budget();
    let elapsed = start.elapsed();

    println!(
        "Elapsed: {:?}. Passes: {}",
        elapsed,
        kv::get::<usize>("passes"),
    );

    println!(
        "DScale sequential performance: steps/sec {:.2}",
        kv::get::<usize>("passes") as f64 / elapsed.as_secs_f64()
    );
}
