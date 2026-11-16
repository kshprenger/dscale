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

impl Process for HeavyProcess {
    async fn run(mut self, ctx: ProcessContext) {
        self.work_duration = ctx.kv_get::<Duration>(WORK_DURATION);
        ctx.schedule_timer_after(Jiffies(100));
        loop {
            match ctx.next_event().await {
                ProcessEvent::Message { .. } => self.do_work(),
                ProcessEvent::Timer { .. } => {
                    self.do_work();
                    ctx.broadcast(SomeMessage {});
                    ctx.schedule_timer_after(Jiffies(100));
                }
            }
        }
    }
}
