use dscale::{services::kv, *};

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

impl Process for Sender {
    fn on_start(&mut self, _seed: Seed) {
        schedule_timer_after(Jiffies(1));
    }

    fn on_message(&mut self, _from: Pid, _message: MessagePtr) {
        unreachable!()
    }

    fn on_timer(&mut self, _id: TimerId) {
        send_random_from_pool(RECV_POOL, DataMessage { real_payload: 42 });
        schedule_timer_after(Jiffies(1));
    }
}

#[derive(Default)]
pub struct Receiver {}

impl Process for Receiver {
    fn on_start(&mut self, _seed: Seed) {}

    fn on_message(&mut self, _from: Pid, message: MessagePtr) {
        assert!(message.is::<DataMessage>());
        kv::modify::<usize>("messages_received", |x| *x += 1);
    }

    fn on_timer(&mut self, _id: TimerId) {}
}
