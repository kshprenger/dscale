use dscale::{global::kv, *};
use examples::bandwidth::{Receiver, Sender};

fn main() {
    let base = || {
        SimulationBuilder::default()
            .add_pool::<Sender>("Senders", 1)
            .add_pool::<Receiver>("Receivers", 1)
            .vnic_bandwidth(BandwidthConfig::Unbounded)
            .within_pool_latency(
                "Senders",
                Distr::Uniform {
                    low: Jiffies(10),
                    high: Jiffies(10),
                },
            )
            .within_pool_latency(
                "Receivers",
                Distr::Uniform {
                    low: Jiffies(10),
                    high: Jiffies(10),
                },
            )
            .between_pool_latency(
                "Senders",
                "Receivers",
                Distr::Uniform {
                    low: Jiffies(10),
                    high: Jiffies(10),
                },
            )
            .time_budget(Jiffies(10_000))
            .seq_sched()
            .seed(42)
    };

    let mut unbounded = base().vnic_bandwidth(BandwidthConfig::Unbounded).build();

    kv::set::<usize>("messages_sent", 0);
    kv::set::<usize>("messages_received", 0);

    unbounded.run_full_budget();

    let received_unbouded = kv::get::<usize>("messages_received");

    drop(unbounded);

    let mut bounded = base()
        .vnic_bandwidth(BandwidthConfig::Bounded {
            inbound: 1,
            outbound: 1,
        })
        .build();

    kv::set::<usize>("messages_sent", 0);
    kv::set::<usize>("messages_received", 0);

    bounded.run_full_budget();

    let received_bounded = kv::get::<usize>("messages_received");

    drop(bounded);

    assert!(
        received_bounded < received_unbouded,
        "Bounded: {received_bounded} should receive fewer messages than unbounded: {received_unbouded}",
    );
}
