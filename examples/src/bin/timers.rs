use dscale::{services::kv, *};
use examples::timers::LazyPingPong;

fn main() {
    let pool_name = "pool";

    let mut sim = SimulationBuilder::default()
        .add_pool::<LazyPingPong>(pool_name, 2)
        .vnic_bandwidth(BandwidthConfig::Unbounded)
        .within_pool_latency(
            pool_name,
            Distr::Uniform {
                low: Jiffies(10),
                high: Jiffies(50),
            },
        )
        .time_budget(Jiffies(10_000))
        .seed(42)
        .build();

    kv::set::<usize>("heartbeats", 0);
    kv::set::<usize>("pings_received", 0);
    kv::set::<usize>("pongs_received", 0);

    sim.run_full_budget();

    let heartbeats = kv::get::<usize>("heartbeats");
    let pings = kv::get::<usize>("pings_received");
    let pongs = kv::get::<usize>("pongs_received");

    assert_eq!(pings, 5);
    assert_eq!(pongs, 5);
    assert_eq!(heartbeats, 19);
}
