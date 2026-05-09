use dscale::{global::kv, *};
use examples::multidc_pingpong::{PINGERS_POOL_NAME, PONGERS_POOL_NAME, PingProcess, PongProcess};

fn main() {
    let mut sim = SimulationBuilder::default()
        .add_pool::<PingProcess>(PINGERS_POOL_NAME, 3)
        .add_pool::<PongProcess>(PONGERS_POOL_NAME, 2)
        .vnic_bandwidth(BandwidthConfig::Unbounded)
        .within_pool_latency(
            PINGERS_POOL_NAME,
            Distr::Uniform {
                low: Jiffies(0),
                high: Jiffies(10),
            },
        )
        .within_pool_latency(
            PONGERS_POOL_NAME,
            Distr::Uniform {
                low: Jiffies(0),
                high: Jiffies(10),
            },
        )
        .between_pool_latency(
            PINGERS_POOL_NAME,
            PONGERS_POOL_NAME,
            Distr::Uniform {
                low: Jiffies(10),
                high: Jiffies(20),
            },
        )
        .time_budget(Jiffies(100_000))
        .seed(5)
        .build();

    kv::set::<usize>("pings", 0);
    kv::set::<usize>("pongs", 0);

    sim.run_full_budget();

    let pings = kv::get::<usize>("pings");
    let pongs = kv::get::<usize>("pongs");

    assert_eq!(pings, 9981);
    assert_eq!(pongs, 9980);
}
