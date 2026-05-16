use std::time::Instant;

use dscale::{services::kv, *};
use examples::ring::{RING_POOL_NAME, Ring};

fn main() {
    let ring_size = 1000;

    let mut sim = SimulationBuilder::default()
        .add_pool::<Ring>(RING_POOL_NAME, ring_size)
        .vnic_bandwidth(BandwidthConfig::Unbounded)
        .within_pool_latency(
            RING_POOL_NAME,
            Distr::Uniform {
                low: Jiffies(1),
                high: Jiffies(10),
            },
        )
        .time_budget(Jiffies(100_000_000))
        .seq_sched()
        .seed(5)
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
