use dscale::{services::kv, *};
use examples::ring::{RING_POOL_NAME, Ring};

fn main() {
    let ring_size = 6;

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
        .time_budget(Jiffies(1_000))
        .seed(5)
        // Split ring
        // only 2 passes succeess (3 send in total)
        .break_link(Jiffies(0), Jiffies(1000), 2, 3)
        .seq_sched()
        .build();

    kv::set::<usize>("passes", 0);

    sim.run_full_budget();

    let passes = kv::get::<usize>("passes");

    assert_eq!(passes, 3)
}
