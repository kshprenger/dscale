use dscale::{global::kv, *};

#[derive(Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub struct BroadcastMessage {
    pub data: u64,
}

impl Message for BroadcastMessage {}

#[derive(Default)]
pub struct BroadcastProcess {}

impl ProcessHandle for BroadcastProcess {
    fn on_start(&mut self, _seed: Seed) {
        if pid() == 0 {
            schedule_timer_after(Jiffies(100));
        }
    }

    fn on_message(&mut self, from: Pid, message: MessagePtr) {
        let msg = message.as_type::<BroadcastMessage>();
        dscale_debug!("Received broadcast from {}: data={}", from, msg.data);

        assert_eq!(msg.data, 42);

        kv::modify::<usize>("broadcast_received", |x| *x += 1);
    }

    fn on_timer(&mut self, _id: TimerId) {
        dscale_debug!("Broadcasting value 42");
        broadcast(BroadcastMessage { data: 42 });
        schedule_timer_after(Jiffies(100));
    }
}
