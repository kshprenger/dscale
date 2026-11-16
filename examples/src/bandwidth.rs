use dscale::*;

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
    async fn run(self, ctx: ProcessContext) {
        loop {
            ctx.sleep(Jiffies(1)).await;
            ctx.send_random_from_pool(RECV_POOL, DataMessage { real_payload: 42 });
        }
    }
}

#[derive(Default)]
pub struct Receiver {}

impl Process for Receiver {
    async fn run(self, ctx: ProcessContext) {
        loop {
            let (_, message) = ctx.recv().await;
            assert!(message.is::<DataMessage>());
            ctx.kv_modify::<usize>("messages_received", |x| *x += 1);
        }
    }
}
