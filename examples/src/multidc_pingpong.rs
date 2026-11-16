use dscale::*;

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
    async fn run(self, ctx: ProcessContext) {
        loop {
            ctx.send_random_from_pool(PONG_POOL, Ping);
            ctx.kv_modify::<usize>("pings", |p| *p += 1);
            let (_, message) = ctx.recv().await;
            assert!(message.is::<Pong>());
        }
    }
}

#[derive(Default)]
pub struct PongProcess {}

impl Process for PongProcess {
    async fn run(self, ctx: ProcessContext) {
        loop {
            let (_, message) = ctx.recv().await;
            assert!(message.is::<Ping>());
            ctx.send_random_from_pool(PING_POOL, Pong);
            ctx.kv_modify::<usize>("pongs", |p| *p += 1);
        }
    }
}
