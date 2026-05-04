use dscale::{global::kv, *};
use examples::multidc_pingpong::{PingProcess, PongProcess};

fn main() {
    let mut sim = SimulationBuilder::default()
        .add_pool::<PingProcess>("Pingers", 3)
        .add_pool::<PongProcess>("Pongers", 2)
        .vnic_bandwidth(BandwidthConfig::Unbounded)
        .within_pool_latency(
            "Pingers",
            Distr::Uniform {
                low: Jiffies(0),
                high: Jiffies(10),
            },
        )
        .within_pool_latency(
            "Pongers",
            Distr::Uniform {
                low: Jiffies(0),
                high: Jiffies(10),
            },
        )
        .between_pool_latency(
            "Pingers",
            "Pongers",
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
