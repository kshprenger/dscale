use dscale::*;

#[derive(Debug)]
struct Probe;
impl Message for Probe {}

async fn echo(ctx: ProcessContext) {
    loop {
        let (client, _) = ctx.recv().await;
        ctx.sleep(Jiffies(5)).await;
        ctx.send(client, Probe);
    }
}

fn main() {
    let mut sim = SimulationBuilder::new()
        .add_to_pool_with("server", 1, echo)
        .add_to_pool_with("client", 1, |ctx| async move {
            for attempt in 0..3 {
                ctx.sleep_until(Jiffies(attempt * 25)).await;
                ctx.send_random_from_pool("server", Probe);
                let reply = ctx.timeout(Jiffies(20), ctx.recv()).await;
                println!(
                    "attempt {attempt}: reply={} at {:?}",
                    reply.is_some(),
                    ctx.now()
                );
            }
        })
        .default_latency(LatencyDistribution::Constant { value: Jiffies(2) })
        .time_budget(Jiffies(100))
        .build();
    println!("{:?}", sim.run_full_budget());
}
