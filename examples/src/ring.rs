use dscale::*;

use crate::SOME_POOL;

#[derive(Debug)]
pub struct RingMessage {}

impl Message for RingMessage {}

#[derive(Default)]
pub struct Ring {
    ring_size: usize,
}

impl Process for Ring {
    async fn run(mut self, ctx: ProcessContext) {
        self.ring_size = ctx.list_pool(SOME_POOL).len();
        if ctx.pid() == 0 {
            self.pass_next(&ctx);
        }
        loop {
            let (_from, _message) = ctx.recv().await;
            self.pass_next(&ctx);
        }
    }
}

impl Ring {
    fn pass_next(&self, ctx: &ProcessContext) {
        ctx.kv_modify::<usize>("passes", |p| *p += 1);
        ctx.send((ctx.pid() + 1) % self.ring_size, RingMessage {});
    }
}
