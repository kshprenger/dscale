use dscale::{services::kv, *};
use examples::ring::{RING_POOL_NAME, Ring};

fn main() {
    let mut sim = SimulationBuilder::default()
        .add_pool::<Ring>(RING_POOL_NAME, 100)
        .vnic_bandwidth(BandwidthConfig::Unbounded)
        .within_pool_latency(
            RING_POOL_NAME,
            Distr::Uniform {
                low: Jiffies(1),
                high: Jiffies(10),
            },
        )
        .time_budget(Jiffies(1_000_000))
        .seq_sched()
        .seed(42)
        .build();

    kv::set::<usize>("passes", 0);

    let chunk = Jiffies(100_000);
    let mut total_steps = 0;
    loop {
        let status = sim.run_sub_budget(chunk);
        total_steps += status.steps();
        println!(
            "status={:?}, passes={}, total_steps={}",
            status,
            kv::get::<usize>("passes"),
            total_steps,
        );
        match status {
            RunStatus::Completed { .. } => {}
            RunStatus::BudgetExhausted { .. } | RunStatus::NoMoreEvents { .. } => break,
        }
    }
}
