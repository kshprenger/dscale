use std::time::{Duration, Instant};

use dscale::*;

use crate::WORK_DURATION;

#[derive(Debug)]
pub struct SomeMessage {}

impl Message for SomeMessage {}

#[derive(Default)]
pub struct HeavyProcess {
    work_duration: Duration,
}

impl HeavyProcess {
    fn do_work(&self) {
        let start = Instant::now();
        while start.elapsed() < self.work_duration {}
    }
}

impl HeavyProcess {
    fn start(&mut self, ctx: &ProcessContext) {
        self.work_duration = ctx.kv_get::<Duration>(WORK_DURATION);
        ctx.schedule_timer_after(Jiffies(100));
    }

    fn message(&mut self, _ctx: &ProcessContext, _from: Pid, _message: MessagePtr) {
        self.do_work();
    }

    fn timer(&mut self, ctx: &ProcessContext, _id: TimerId) {
        self.do_work();
        ctx.broadcast(SomeMessage {});
        ctx.schedule_timer_after(Jiffies(100));
    }
}
impl Process for HeavyProcess {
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
