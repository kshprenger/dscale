use dscale::*;

#[derive(Clone, Eq, PartialEq, PartialOrd, Ord)]
pub struct HeavyMessage {
    pub nonce: u64,
}

impl Message for HeavyMessage {}

#[derive(Default)]
pub struct HeavyProcess {}

/// Simulate CPU-heavy work per step (e.g. signature verification, hashing).
fn busy_work(nonce: u64) -> u64 {
    let mut hash = nonce;
    for _ in 0..1000_000 {
        hash = std::hint::black_box(hash.wrapping_mul(6364136223846793005).wrapping_add(1));
    }
    hash
}

impl ProcessHandle for HeavyProcess {
    fn on_start(&mut self, _seed: Seed) {
        schedule_timer_after(Jiffies(100));
    }

    fn on_message(&mut self, _from: Pid, message: MessagePtr) {
        let msg = message.as_type::<HeavyMessage>();
        let _ = busy_work(msg.nonce);
    }

    fn on_timer(&mut self, _id: TimerId) {
        let nonce = busy_work(pid() as u64);
        broadcast(HeavyMessage { nonce });
        schedule_timer_after(Jiffies(100));
    }
}
