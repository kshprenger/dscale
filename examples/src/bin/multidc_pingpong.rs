use dscale::{services::kv, *};
use examples::{
    PING_POOL, PONG_POOL,
    multidc_pingpong::{PingProcess, PongProcess},
};

fn main() {
    let mut sim = SimulationBuilder::new()
        .add_to_pool::<PingProcess>(PING_POOL, 3)
        .add_to_pool::<PongProcess>(PONG_POOL, 2)
        .default_latency(LatencyDistribution::Uniform {
            low: Jiffies(0),
            high: Jiffies(10),
        })
        .between_pool_latency(
            PING_POOL,
            PONG_POOL,
            LatencyDistribution::Uniform {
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

    assert_eq!(pings, 9982);
    assert_eq!(pongs, 9979);
}
