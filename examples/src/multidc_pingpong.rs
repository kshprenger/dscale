use dscale::{services::kv, *};

pub const PINGERS_POOL_NAME: &str = "pingers";
pub const PONGERS_POOL_NAME: &str = "pongers";

pub struct Ping;
pub struct Pong;

impl Message for Ping {}
impl Message for Pong {}

#[derive(Default)]
pub struct PingProcess {}

impl Process for PingProcess {
    fn on_start(&mut self, _seed: Seed) {
        send_random_from_pool(PONGERS_POOL_NAME, Ping);
        kv::modify::<usize>("pings", |p| *p += 1);
    }

    fn on_message(&mut self, _from: Pid, message: MessagePtr) {
        let _ = message.is::<Pong>();
        send_random_from_pool(PONGERS_POOL_NAME, Ping);
        kv::modify::<usize>("pings", |p| *p += 1);
    }

    fn on_timer(&mut self, _id: TimerId) {}
}

#[derive(Default)]
pub struct PongProcess {}

impl Process for PongProcess {
    fn on_start(&mut self, _seed: Seed) {}

    fn on_message(&mut self, _from: Pid, message: MessagePtr) {
        let _ = message.is::<Ping>();
        send_random_from_pool(PINGERS_POOL_NAME, Pong);
        kv::modify::<usize>("pongs", |p| *p += 1);
    }

    fn on_timer(&mut self, _id: TimerId) {}
}
