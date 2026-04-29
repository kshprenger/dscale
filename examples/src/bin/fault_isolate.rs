use std::time::Instant;

use dscale::{global::kv, *};
use examples::broadcast::BroadcastProcess;

fn main() {
    kv::set::<usize>("broadcast_received", 0);

    let mut sim = SimulationBuilder::default()
        .add_pool::<BroadcastProcess>("Pool", 5)
        .vnic_bandwidth(BandwidthConfig::Unbounded)
        .within_pool_latency("Pool", Distr::Uniform(Jiffies(0), Jiffies(10)))
        .time_budget(Jiffies(10_000))
        .seed(123)
        // Isolate broadcaster
        .isolate(Jiffies(0), Jiffies(9000), 0)
        .seq_sched()
        .build();

    let start = Instant::now();
    sim.run_full_budget();
    let elapsed = start.elapsed();

    let received_count = kv::get::<usize>("broadcast_received");
    println!(
        "Elapsed: {:?}. Broadcast messages received: {}",
        elapsed, received_count
    );
    assert_eq!(received_count, 50)
}
