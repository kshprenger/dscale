use dscale::{services::kv, *};
use examples::{SOME_POOL, broadcast::BroadcastProcess};

#[derive(Clone, Copy)]
struct Params {
    pool_size: usize,
    max_latency: usize,
    seed: Seed,
}

fn main() {
    let pool_sizes = [3usize, 5, 7, 9, 11];
    let latencies = [5usize, 10, 20, 40];
    let seeds = [1u64, 7, 42, 123, 999];

    let mut grid = Vec::new();
    for &pool_size in &pool_sizes {
        for &max_latency in &latencies {
            for &seed in &seeds {
                grid.push(Params {
                    pool_size,
                    max_latency,
                    seed,
                });
            }
        }
    }
    assert_eq!(grid.len(), 100);

    let results = mpi::distribute(grid, |p| {
        let mut sim = SimulationBuilder::new()
            .add_to_pool::<BroadcastProcess>(SOME_POOL, p.pool_size)
            .within_pool_latency(
                SOME_POOL,
                LatencyDistribution::Uniform {
                    low: Jiffies(0),
                    high: Jiffies(p.max_latency),
                },
            )
            .time_budget(Jiffies(100_000))
            .seed(p.seed)
            .build();

        kv::set::<usize>("broadcast_received", 0);
        sim.run_full_budget();
        (p, kv::get::<usize>("broadcast_received"))
    });

    for (p, received) in results {
        println!(
            "rank {}/{}: pool_size={} max_latency={} seed={} broadcast_received={received}",
            mpi::rank(),
            mpi::size(),
            p.pool_size,
            p.max_latency,
            p.seed,
        );
    }
}
