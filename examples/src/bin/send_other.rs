use dscale::{services::kv, *};
use examples::{KEY_MESSAGES_RECEIVED, SOME_POOL};

#[derive(Debug)]
pub struct SomeMessage {}

impl Message for SomeMessage {}

#[derive(Default)]
pub struct Proc {}

impl Proc {
    fn start(&mut self, ctx: &ProcessContext) {
        ctx.send_other(SomeMessage {});
    }

    fn message(&mut self, ctx: &ProcessContext, _from: Pid, _message: MessagePtr) {
        ctx.kv_modify::<usize>(KEY_MESSAGES_RECEIVED, |x| *x += 1);
    }

    fn timer(&mut self, _ctx: &ProcessContext, _id: TimerId) {
        unimplemented!()
    }
}
impl Process for Proc {
    async fn run(mut self, ctx: ProcessContext) {
        self.start(&ctx);
        loop {
            match ctx.next_event().await {
                ProcessEvent::Message { from, message } => self.message(&ctx, from, message),
                ProcessEvent::Timer { id } => self.timer(&ctx, id),
            }
        }
    }
}

fn main() {
    let pool_size = 100;
    let mut sim = SimulationBuilder::new()
        .add_to_pool::<Proc>(SOME_POOL, pool_size)
        .default_latency(LatencyDistribution::Constant {
            value: Jiffies(100),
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
