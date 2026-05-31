use dscale::{services::kv, *};
use examples::{SOME_POOL, broadcast::BroadcastProcess};

fn main() {
    let mut sim = SimulationBuilder::default()
        .add_pool::<BroadcastProcess>(SOME_POOL, 5)
        .vnic_bandwidth(BandwidthConfig::Unbounded)
        .within_pool_latency(
            SOME_POOL,
            Distr::Uniform {
                low: Jiffies(0),
                high: Jiffies(10),
            },
        )
        .time_budget(Jiffies(100_0000))
        .seed(123)
        .build();

    kv::set::<usize>("broadcast_received", 0);

    sim.run_full_budget();

    let received_count = kv::get::<usize>("broadcast_received");
    assert_eq!(received_count, 49995);
}
