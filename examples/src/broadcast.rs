use dscale::*;

#[derive(Debug)]
pub struct BroadcastMessage {
    pub data: u64,
}

impl Message for BroadcastMessage {}

#[derive(Default)]
pub struct BroadcastProcess {}

impl BroadcastProcess {
    fn start(&mut self, ctx: &ProcessContext) {
        if ctx.pid() == 0 {
            ctx.schedule_timer_after(Jiffies(100));
        }
    }

    fn message(&mut self, ctx: &ProcessContext, from: Pid, message: MessagePtr) {
        let msg = message.as_type::<BroadcastMessage>();
        dscale_debug!("Received broadcast from {}: data={}", from, msg.data);

        assert_eq!(msg.data, 42);

        ctx.kv_modify::<usize>("broadcast_received", |x| *x += 1);
    }

    fn timer(&mut self, ctx: &ProcessContext, _id: TimerId) {
        dscale_debug!("Broadcasting value 42");
        ctx.broadcast(BroadcastMessage { data: 42 });
        ctx.schedule_timer_after(Jiffies(100));
    }
}
impl Process for BroadcastProcess {
    async fn run(mut self, ctx: ProcessContext) {
        self.start(&ctx);
        loop {
            match ctx.next_event().await {
                ProcessEvent::Message { from, message } => self.message(&ctx, from, message),
                ProcessEvent::Timer { id } => self.timer(&ctx, id),
            }
        }
    }
}
