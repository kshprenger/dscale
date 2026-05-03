use dscale::{global::kv, *};

#[derive(Clone, Eq, PartialEq, PartialOrd, Ord)]
pub struct Ping;
#[derive(Clone, Eq, PartialEq, PartialOrd, Ord)]
pub struct Pong;

impl Message for Ping {}
impl Message for Pong {}

#[derive(Default)]
pub struct PingProcess {}

impl ProcessHandle for PingProcess {
    fn on_start(&mut self, _seed: Seed) {
        send_random_from_pool("Pongers", Ping);
        kv::modify::<usize>("pings", |p| *p += 1);
    }

    fn on_message(&mut self, _from: Pid, message: MessagePtr) {
        let _ = message.is::<Pong>();
        send_random_from_pool("Pongers", Ping);
        kv::modify::<usize>("pings", |p| *p += 1);
    }

    fn on_timer(&mut self, _id: TimerId) {}
}

#[derive(Default)]
pub struct PongProcess {}

impl ProcessHandle for PongProcess {
    fn on_start(&mut self, _seed: Seed) {}

    fn on_message(&mut self, _from: Pid, message: MessagePtr) {
        let _ = message.is::<Ping>();
        send_random_from_pool("Pingers", Pong);
        kv::modify::<usize>("pongs", |p| *p += 1);
    }

    fn on_timer(&mut self, _id: TimerId) {}
}
