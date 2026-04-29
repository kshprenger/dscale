use std::time::Instant;

use dscale::{global::kv, *};
use examples::ring::Ring;

fn main() {
    let ring_size = 6;

    let mut sim = SimulationBuilder::default()
        .add_pool::<Ring>("RingPool", ring_size)
        .vnic_bandwidth(BandwidthConfig::Unbounded)
        .within_pool_latency("RingPool", Distr::Uniform(Jiffies(1), Jiffies(10)))
        .time_budget(Jiffies(1_000))
        .seed(5)
        // Split ring
        // only 2 passes succeess (3 send in total)
        .break_link(Jiffies(0), Jiffies(1000), 2, 3)
        .seq_sched()
        .build();

    kv::set::<usize>("passes", 0);

    let start = Instant::now();
    sim.run_full_budget();
    let elapsed = start.elapsed();

    let passes = kv::get::<usize>("passes");

    println!("Elapsed: {:?}. Passes: {passes}", elapsed,);

    assert_eq!(passes, 3)
}
