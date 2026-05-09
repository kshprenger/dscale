use std::{thread::sleep, time::Duration};

use dscale::{global::kv, *};

pub const WORK_DURATION_KEY: &str = "work_duration";

#[derive(Clone, Eq, PartialEq, PartialOrd, Ord)]
pub struct SomeMessage {}

impl Message for SomeMessage {}

#[derive(Default)]
pub struct HeavyProcess {
    work_duration: Duration,
}

impl ProcessHandle for HeavyProcess {
    fn on_start(&mut self, _seed: Seed) {
        self.work_duration = kv::get::<Duration>(WORK_DURATION_KEY);
        schedule_timer_after(Jiffies(100));
    }

    fn on_message(&mut self, _from: Pid, _message: MessagePtr) {
        sleep(self.work_duration);
    }

    fn on_timer(&mut self, _id: TimerId) {
        sleep(self.work_duration);
        broadcast(SomeMessage {});
        schedule_timer_after(Jiffies(100));
    }
}
