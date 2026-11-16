use dscale::*;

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
    async fn run(mut self, ctx: ProcessContext) {
        let timer_id = ctx.schedule_timer_after(Jiffies(1000));
        self.heartbeat_timer = timer_id;
        dscale_debug!("Scheduled heartbeat timer {timer_id} to fire in 1000 jiffies",);

        if ctx.pid() == 0 {
            ctx.send(1, LazyPingPongMessage::Ping);
        }
        loop {
            match ctx.next_event().await {
                ProcessEvent::Message { from, message } => {
                    let m = message.as_type::<LazyPingPongMessage>();

                    match m {
                        LazyPingPongMessage::Ping => {
                            dscale_debug!("Received Ping from Process {from}");
                            ctx.kv_modify::<usize>("pings_received", |count| *count += 1);
                            let timer_id = ctx.schedule_timer_after(Jiffies(500));
                            dscale_debug!("Scheduling delayed pong response with timer {timer_id}");
                        }

                        LazyPingPongMessage::DelayedPong => {
                            dscale_debug!("Received DelayedPong from Process {from}");
                            ctx.kv_modify::<usize>("pongs_received", |count| *count += 1);
                            self.ping_count += 1;
                            if self.ping_count < 5 {
                                ctx.send(from, LazyPingPongMessage::Ping);
                            }
                        }
                    }
                }
                ProcessEvent::Timer { id: timer_id } => {
                    dscale_debug!("Timer {timer_id} fired");

                    let heartbeat_id = self.heartbeat_timer;
                    if timer_id == heartbeat_id {
                        dscale_debug!("Heartbeat timer fired");
                        ctx.kv_modify::<usize>("heartbeats", |count| *count += 1);

                        let new_timer_id = ctx.schedule_timer_after(Jiffies(1000));
                        self.heartbeat_timer = new_timer_id;
                        continue;
                    }

                    dscale_debug!("Delayed response timer fired - sending DelayedPong");
                    if ctx.pid() == 1 {
                        ctx.send(0, LazyPingPongMessage::DelayedPong);
                    }
                }
            }
        }
    }
}
