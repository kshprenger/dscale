use std::time::{Duration, Instant};

use dscale::{services::kv, *};

pub const WORK_DURATION_KEY: &str = "work_duration";

pub struct SomeMessage {}

impl Message for SomeMessage {}

#[derive(Default)]
pub struct HeavyProcess {
    work_duration: Duration,
}

impl HeavyProcess {
    fn do_work(&self) {
        let start = Instant::now();
        while Instant::now() - start < self.work_duration {}
    }
}

impl Process for HeavyProcess {
    fn on_start(&mut self, _seed: Seed) {
        self.work_duration = kv::get::<Duration>(WORK_DURATION_KEY);
        schedule_timer_after(Jiffies(100));
    }

    fn on_message(&mut self, _from: Pid, _message: MessagePtr) {
        self.do_work();
    }

    fn on_timer(&mut self, _id: TimerId) {
        self.do_work();
        broadcast(SomeMessage {});
        schedule_timer_after(Jiffies(100));
    }
}
