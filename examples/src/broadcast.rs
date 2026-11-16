use dscale::*;

#[derive(Debug)]
pub struct BroadcastMessage {
    pub data: u64,
}

impl Message for BroadcastMessage {}

#[derive(Default)]
pub struct BroadcastProcess {}

impl Process for BroadcastProcess {
    async fn run(self, ctx: ProcessContext) {
        if ctx.pid() == 0 {
            ctx.schedule_timer_after(Jiffies(100));
        }
        loop {
            match ctx.next_event().await {
                ProcessEvent::Message { from, message } => {
                    let msg = message.as_type::<BroadcastMessage>();
                    dscale_debug!("Received broadcast from {}: data={}", from, msg.data);

                    assert_eq!(msg.data, 42);

                    ctx.kv_modify::<usize>("broadcast_received", |x| *x += 1);
                }
                ProcessEvent::Timer { .. } => {
                    dscale_debug!("Broadcasting value 42");
                    ctx.broadcast(BroadcastMessage { data: 42 });
                    ctx.schedule_timer_after(Jiffies(100));
                }
            }
        }
    }
}
