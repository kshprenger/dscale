use dscale::{global::kv, *};

#[derive(Clone, Eq, PartialEq, PartialOrd, Ord)]
pub struct RingMessage {}

impl Message for RingMessage {}

#[derive(Default)]
pub struct Ring {
    ring_size: usize,
}

impl ProcessHandle for Ring {
    fn on_start(&mut self, _seed: Seed) {
        self.ring_size = list_pool("RingPool").len();
        if pid() == 0 {
            self.pass_next();
        }
    }

    fn on_message(&mut self, _from: Pid, _message: MessagePtr) {
        self.pass_next();
    }

    fn on_timer(&mut self, _id: TimerId) {}
}

impl Ring {
    fn pass_next(&self) {
        kv::modify::<usize>("passes", |p| *p += 1);
        send_to((pid() + 1) % self.ring_size, RingMessage {});
    }
}
