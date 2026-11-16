use dscale::*;

use crate::RECV_POOL;

#[derive(Debug)]
pub struct DataMessage {
    pub real_payload: u64,
}

impl Message for DataMessage {
    fn virtual_size(&self) -> usize {
        1000
    }
}

#[derive(Default)]
pub struct Sender {}

impl Sender {
    fn start(&mut self, ctx: &ProcessContext) {
        ctx.schedule_timer_after(Jiffies(1));
    }

    fn message(&mut self, _ctx: &ProcessContext, _from: Pid, _message: MessagePtr) {
        unreachable!()
    }

    fn timer(&mut self, ctx: &ProcessContext, _id: TimerId) {
        ctx.send_random_from_pool(RECV_POOL, DataMessage { real_payload: 42 });
        ctx.schedule_timer_after(Jiffies(1));
    }
}
impl Process for Sender {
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

#[derive(Default)]
pub struct Receiver {}

impl Receiver {
    fn start(&mut self, _ctx: &ProcessContext) {}

    fn message(&mut self, ctx: &ProcessContext, _from: Pid, message: MessagePtr) {
        assert!(message.is::<DataMessage>());
        ctx.kv_modify::<usize>("messages_received", |x| *x += 1);
    }

    fn timer(&mut self, _ctx: &ProcessContext, _id: TimerId) {}
}
impl Process for Receiver {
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
