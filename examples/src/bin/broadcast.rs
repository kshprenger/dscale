use dscale::{global::kv, *};
use examples::broadcast::BroadcastProcess;

fn main() {
    kv::set::<usize>("broadcast_received", 0);

    let mut sim = SimulationBuilder::default()
        .add_pool::<BroadcastProcess>("BroadcastPool", 5)
        .vnic_bandwidth(BandwidthConfig::Unbounded)
        .within_pool_latency(
            "BroadcastPool",
            Distr::Uniform {
                low: Jiffies(0),
                high: Jiffies(10),
            },
        )
        .time_budget(Jiffies(100_0000))
        .seed(123)
        .build();

    sim.run_full_budget();

    let received_count = kv::get::<usize>("broadcast_received");
    println!(" Broadcast messages received: {received_count}");
    assert_eq!(received_count, 49995);
}
