use dscale::{services::kv, *};
use examples::{KEY_MESSAGES_RECEIVED, SOME_POOL};

#[derive(Debug)]
pub struct SomeMessage {}

impl Message for SomeMessage {}

#[derive(Default)]
pub struct Proc {}

impl dscale::Process for Proc {
    fn on_start(&mut self) {
        dscale::send_other(SomeMessage {});
    }

    fn on_message(&mut self, _from: Pid, _message: MessagePtr) {
        kv::modify::<usize>(KEY_MESSAGES_RECEIVED, |x| *x += 1);
    }

    fn on_timer(&mut self, _id: TimerId) {
        unimplemented!()
    }
}

fn main() {
    let pool_size = 100;
    let mut sim = SimulationBuilder::new()
        .add_pool::<Proc>(SOME_POOL, pool_size)
        .default_latency(LatencyDistribution::Uniform {
            low: Jiffies(100),
            high: Jiffies(100),
        })
        .name("send_other demo")
        .seq_sched()
        .time_budget(Jiffies(10000))
        .seed(123)
        .build();

    kv::set(KEY_MESSAGES_RECEIVED, 0usize);
    sim.run_full_budget();
    let messages_received = kv::get::<usize>(KEY_MESSAGES_RECEIVED);
    assert_eq!(messages_received, pool_size * (pool_size - 1));
}
