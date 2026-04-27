use dscale::{
    global::{configuration::process_number, kv},
    *,
};

#[derive(Clone, Eq, PartialEq, PartialOrd, Ord)]
pub struct RingMessage {}

impl Message for RingMessage {}

#[derive(Default)]
pub struct Ring {}

fn pass_next() {
    kv::modify::<usize>("passes", |p| *p += 1);
    send_to((pid() + 1) % process_number(), RingMessage {});
}

impl ProcessHandle for Ring {
    fn on_start(&mut self) {
        if pid() == 0 {
            pass_next();
        }
    }

    fn on_message(&mut self, _from: Pid, _message: MessagePtr) {
        pass_next();
    }

    fn on_timer(&mut self, _id: TimerId) {}
}
