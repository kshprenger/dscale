use std::time::Instant;

use dscale::*;
use examples::heavy_broadcast::HeavyProcess;

fn main() {
    let num_procs = 200;

    let base_sim = || {
        SimulationBuilder::default()
            .add_pool::<HeavyProcess>("heavy", num_procs)
            .vnic_bandwidth(BandwidthConfig::Unbounded)
            .within_pool_latency(
                "heavy",
                Distr::Pareto {
                    scale: Jiffies(100),
                    shape: 2.0,
                },
            )
            .time_budget(Jiffies(usize::MAX))
            .seed(42)
    };

    let k_steps = 10_000;

    let mut seq = base_sim().seq_sched().build();
    let start = Instant::now();
    seq.run_steps(k_steps);
    let det_elapsed = start.elapsed();
    drop(seq);

    println!("Sequential: {:?}", det_elapsed);

    let mut par = base_sim().par_sched(Threads::MatchCores).build();
    let start = Instant::now();
    par.run_steps(k_steps);
    let par_elapsed = start.elapsed();
    drop(par);

    println!("Scalable: {:?}", par_elapsed);

    let speedup = det_elapsed.as_secs_f64() / par_elapsed.as_secs_f64();

    println!("Speedup: {:.2}x", speedup);

    assert!(speedup > 1.0)
}
