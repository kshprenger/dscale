use std::time::Duration;

use dscale::*;

#[derive(Clone, Eq, PartialEq, PartialOrd, Ord)]
pub struct HeavyMessage {}

impl Message for HeavyMessage {}

#[derive(Default)]
pub struct HeavyProcess {}

impl ProcessHandle for HeavyProcess {
    fn on_start(&mut self, _seed: Seed) {
        schedule_timer_after(Jiffies(100));
    }

    fn on_message(&mut self, _from: Pid, message: MessagePtr) {
        let _ = message.as_type::<HeavyMessage>();
        std::thread::sleep(Duration::from_millis(1));
    }

    fn on_timer(&mut self, _id: TimerId) {
        std::thread::sleep(Duration::from_millis(1));
        broadcast(HeavyMessage {});
        schedule_timer_after(Jiffies(100));
    }
}
