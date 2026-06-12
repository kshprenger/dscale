use std::{
    fs::File,
    time::{Duration, Instant},
};

use dscale::{services::kv, *};
use examples::{WORK_DURATION, heavy_broadcast::HeavyProcess};

fn main() {
    let k_steps = 500_000;

    macro_rules! base_sim {
        () => {
            SimulationBuilder::new()
                .add_pool::<HeavyProcess>("pool", 300)
                .vnic_bandwidth(BandwidthConfig::Unbounded)
                .within_pool_latency(
                    "pool",
                    Distr::Pareto {
                        scale: Jiffies(100),
                        shape: 2.0,
                    },
                )
                .time_budget(Jiffies(usize::MAX))
        };
    }

    let mut file = File::create("heavy_broadcast.csv").unwrap();

    std::iter::once(0)
        .chain((0..=18).map(|i| 2_u64.pow(i)))
        .for_each(|i| {
            let k_attempts = 5;
            let work_duration = Duration::from_nanos(i);
            let avg_speedup = (0..k_attempts)
                .map(|j| {
                    let (seq_elapsed, par_elapsed): (Duration, Duration);
                    {
                        let mut seq = base_sim!().seed(i + j).seq_sched().build();
                        kv::set::<Duration>(WORK_DURATION, work_duration);
                        let start = Instant::now();
                        seq.run_steps(k_steps);
                        seq_elapsed = start.elapsed();
                    }

                    {
                        let mut par = base_sim!()
                            .seed(i + j)
                            .par_sched(ThreadNumber::MatchCores)
                            .build();
                        kv::set::<Duration>(WORK_DURATION, work_duration);
                        let start = Instant::now();
                        par.run_steps(k_steps);
                        par_elapsed = start.elapsed();
                    }

                    let speedup = seq_elapsed.as_secs_f64() / par_elapsed.as_secs_f64();
                    speedup
                })
                .sum::<f64>()
                / k_attempts as f64;
            use std::io::Write;
            file.write(format!("{i}, {avg_speedup}\n").as_bytes())
                .unwrap();
        });
}
