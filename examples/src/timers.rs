use dscale::{services::kv, *};

#[derive(Debug)]
pub enum LazyPingPongMessage {
    Ping,
    DelayedPong,
}

impl Message for LazyPingPongMessage {}

#[derive(Default)]
pub struct LazyPingPong {
    heartbeat_timer: usize,
    ping_count: usize,
}

impl Process for LazyPingPong {
    fn on_start(&mut self, _seed: Seed) {
        let timer_id = schedule_timer_after(Jiffies(1000));
        self.heartbeat_timer = timer_id;
        dscale_debug!("Scheduled heartbeat timer {timer_id} to fire in 1000 jiffies",);

        if pid() == 0 {
            send_to(1, LazyPingPongMessage::Ping);
        }
    }

    fn on_message(&mut self, from: Pid, message: MessagePtr) {
        let m = message.as_type::<LazyPingPongMessage>();

        match m {
            LazyPingPongMessage::Ping => {
                dscale_debug!("Received Ping from Process {from}");
                kv::modify::<usize>("pings_received", |count| *count += 1);

                let timer_id = schedule_timer_after(Jiffies(500));
                dscale_debug!("Scheduling delayed pong response with timer {timer_id}");
            }

            LazyPingPongMessage::DelayedPong => {
                dscale_debug!("Received DelayedPong from Process {from}");
                kv::modify::<usize>("pongs_received", |count| *count += 1);

                self.ping_count += 1;
                if self.ping_count < 5 {
                    send_to(from, LazyPingPongMessage::Ping);
                }
            }
        }
    }

    fn on_timer(&mut self, timer_id: TimerId) {
        dscale_debug!("Timer {timer_id} fired");

        let heartbeat_id = self.heartbeat_timer;
        if timer_id == heartbeat_id {
            dscale_debug!("Heartbeat timer fired");
            kv::modify::<usize>("heartbeats", |count| *count += 1);

            let new_timer_id = schedule_timer_after(Jiffies(1000));
            self.heartbeat_timer = new_timer_id;
            return;
        }

        dscale_debug!("Delayed response timer fired - sending DelayedPong");
        if pid() == 1 {
            send_to(0, LazyPingPongMessage::DelayedPong);
        }
    }
}
