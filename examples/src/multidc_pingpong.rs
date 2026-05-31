use dscale::{services::kv, *};

use crate::{PING_POOL, PONG_POOL};

#[derive(Debug)]
pub struct Ping;
#[derive(Debug)]
pub struct Pong;

impl Message for Ping {}
impl Message for Pong {}

#[derive(Default)]
pub struct PingProcess {}

impl Process for PingProcess {
    fn on_start(&mut self, _seed: Seed) {
        send_random_from_pool(PONG_POOL, Ping);
        kv::modify::<usize>("pings", |p| *p += 1);
    }

    fn on_message(&mut self, _from: Pid, message: MessagePtr) {
        assert!(message.is::<Pong>());
        send_random_from_pool(PONG_POOL, Ping);
        kv::modify::<usize>("pings", |p| *p += 1);
    }

    fn on_timer(&mut self, _id: TimerId) {}
}

#[derive(Default)]
pub struct PongProcess {}

impl Process for PongProcess {
    fn on_start(&mut self, _seed: Seed) {}

    fn on_message(&mut self, _from: Pid, message: MessagePtr) {
        assert!(message.is::<Ping>());
        send_random_from_pool(PING_POOL, Pong);
        kv::modify::<usize>("pongs", |p| *p += 1);
    }

    fn on_timer(&mut self, _id: TimerId) {}
}
