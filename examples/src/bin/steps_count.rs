use dscale::{services::kv, *};
use examples::ring::{RING_POOL_NAME, Ring};

fn main() {
    let mut sim = SimulationBuilder::default()
        .add_pool::<Ring>(RING_POOL_NAME, 10)
        .vnic_bandwidth(BandwidthConfig::Unbounded)
        .within_pool_latency(
            RING_POOL_NAME,
            Distr::Uniform {
                low: Jiffies(1),
                high: Jiffies(1),
            },
        )
        .time_budget(Jiffies(1_000_000))
        .seq_sched()
        .seed(42)
        .build();

    kv::set::<usize>("passes", 0);

    let status = sim.run_steps(100);
    assert_eq!(status.steps(), 100);
    assert_eq!(status, RunStatus::Completed { steps: 100 });
    // 100 steps = 10 on_start + 90 on_message
    // Only pid 0's on_start calls pass_next, plus all 90 on_message calls = 91 passes
    assert_eq!(kv::get::<usize>("passes"), 91);
}
