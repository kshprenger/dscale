use dscale::{global::kv, *};
use examples::bandwidth::{Receiver, Sender};

fn main() {
    let base = || {
        let (send_pool, recv_pool) = ("senders", "receivers");
        SimulationBuilder::default()
            .add_pool::<Sender>(send_pool, 1)
            .add_pool::<Receiver>(recv_pool, 1)
            .vnic_bandwidth(BandwidthConfig::Unbounded)
            .within_pool_latency(
                send_pool,
                Distr::Uniform {
                    low: Jiffies(10),
                    high: Jiffies(10),
                },
            )
            .within_pool_latency(
                recv_pool,
                Distr::Uniform {
                    low: Jiffies(10),
                    high: Jiffies(10),
                },
            )
            .between_pool_latency(
                send_pool,
                recv_pool,
                Distr::Uniform {
                    low: Jiffies(10),
                    high: Jiffies(10),
                },
            )
            .time_budget(Jiffies(10_000))
            .seq_sched()
            .seed(42)
    };

    let (recv_bounded, recv_unbouded): (usize, usize);

    {
        let mut unbounded = base().vnic_bandwidth(BandwidthConfig::Unbounded).build();

        kv::set::<usize>("messages_sent", 0);
        kv::set::<usize>("messages_received", 0);

        unbounded.run_full_budget();

        recv_unbouded = kv::get::<usize>("messages_received");
    }

    {
        let mut bounded = base()
            .vnic_bandwidth(BandwidthConfig::Bounded {
                inbound: 1,
                outbound: 1,
            })
            .build();
        kv::set::<usize>("messages_sent", 0);
        kv::set::<usize>("messages_received", 0);

        bounded.run_full_budget();

        recv_bounded = kv::get::<usize>("messages_received");
    }

    assert!(
        recv_bounded < recv_unbouded,
        "Bounded: {recv_bounded} should receive fewer messages than unbounded: {recv_unbouded}",
    );
}
