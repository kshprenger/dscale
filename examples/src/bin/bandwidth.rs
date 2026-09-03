use dscale::{services::kv, *};
use examples::{
    RECV_POOL, SEND_POOL,
    bandwidth::{Receiver, Sender},
};

fn main() {
    let base = || {
        SimulationBuilder::new()
            .add_to_pool::<Sender>(SEND_POOL, 1)
            .add_to_pool::<Receiver>(RECV_POOL, 1)
            .default_latency(LatencyDistribution::Uniform {
                low: Jiffies(0),
                high: Jiffies(10),
            })
            .between_pool_latency(
                SEND_POOL,
                RECV_POOL,
                LatencyDistribution::Uniform {
                    low: Jiffies(10),
                    high: Jiffies(10),
                },
            )
            .time_budget(Jiffies(10_000))
            .seq_sched()
            .seed(42)
    };

    let (recv_bounded, recv_unbouded, recv_pool_bounded): (usize, usize, usize);

    {
        let mut unbounded = base().build();

        kv::set::<usize>("messages_sent", 0);
        kv::set::<usize>("messages_received", 0);

        unbounded.run_full_budget();

        recv_unbouded = kv::get::<usize>("messages_received");
    }

    {
        let mut bounded = base()
            .jiffies_per_second(1000) // One jiffy == one millisecond
            .default_bandwidth(BandwidthConfig::Bounded {
                inbound: PerSecond::Kb(1) + PerSecond::B(500), // 1.5 Kb per second
                outbound: PerSecond::Mb(1),
            })
            .build();
        kv::set::<usize>("messages_sent", 0);
        kv::set::<usize>("messages_received", 0);

        bounded.run_full_budget();

        recv_bounded = kv::get::<usize>("messages_received");
    }

    {
        // Only SEND_POOL gets a bandwidth cap; RECV_POOL stays on the
        // (unbounded) default.
        let mut pool_bounded = base()
            .jiffies_per_second(1000) // One jiffy == one millisecond
            .pool_bandwidth(
                SEND_POOL,
                BandwidthConfig::Bounded {
                    inbound: PerSecond::Kb(1),
                    outbound: PerSecond::Kb(1),
                },
            )
            .build();
        kv::set::<usize>("messages_sent", 0);
        kv::set::<usize>("messages_received", 0);

        pool_bounded.run_full_budget();

        recv_pool_bounded = kv::get::<usize>("messages_received");
    }

    assert!(
        recv_bounded < recv_unbouded,
        "Bounded: {recv_bounded} should receive fewer messages than unbounded: {recv_unbouded}",
    );
    assert!(
        recv_pool_bounded < recv_unbouded,
        "Pool-bounded: {recv_pool_bounded} should receive fewer messages than unbounded: {recv_unbouded}",
    );
}
