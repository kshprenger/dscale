// DScale: deterministic distributed systems simulator
// Copyright (C) 2026  Konstantin Shprenger

// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.

// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

use crate::runtime::{ExecutorState, InputBatch, ProcessSlot, WakeBatch};
use crate::{
    Pid,
    process::ProcessFactory,
    random::Seed,
    runners::scalable::{
        task::{TaskId, TaskResult},
        thread_number::ThreadNumber,
    },
    services::{self, Services, kv, setup_services},
};
use std::{
    rc::Rc,
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvError, SyncSender},
    },
    thread::{self, JoinHandle},
};

type WorkerOutput = Result<TaskResult, Box<dyn std::any::Any + Send>>;

struct WorkItem {
    pub task_id: TaskId,
    pub pidx: usize,
    pub inputs: InputBatch,
    pub wakes: WakeBatch,
}

struct ThreadHandle {
    join: JoinHandle<()>,
    tx: SyncSender<WorkItem>,
}

struct WorkerSetup {
    services: Arc<Services>,
    per_thread: Vec<Vec<(usize, ProcessFactory)>>,
    result_tx: SyncSender<WorkerOutput>,
    seed: Seed,
}

pub(crate) struct Workers {
    threads: Vec<ThreadHandle>,
    rx: Receiver<WorkerOutput>,
    setup: Option<WorkerSetup>,
    num_procs: usize,
}

impl Workers {
    pub(crate) fn new(
        services: Arc<Services>,
        factories: Vec<ProcessFactory>,
        threads: ThreadNumber,
        seed: Seed,
    ) -> Self {
        let num_procs = factories.len();
        let k_threads: usize = threads.into();

        let (result_tx, result_rx) =
            mpsc::sync_channel::<WorkerOutput>((4 * num_procs).next_power_of_two());

        let mut per_thread: Vec<Vec<(usize, ProcessFactory)>> =
            (0..k_threads).map(|_| Vec::new()).collect();

        for (global_id, factory) in factories.into_iter().enumerate() {
            per_thread[global_id % k_threads].push((global_id, factory));
        }

        Self {
            threads: Vec::new(),
            rx: result_rx,
            setup: Some(WorkerSetup {
                services,
                per_thread,
                result_tx,
                seed,
            }),
            num_procs,
        }
    }

    pub(crate) fn start(&mut self) {
        let WorkerSetup {
            services,
            per_thread,
            result_tx,
            seed,
        } = self.setup.take().expect("workers already started");
        let k_threads = per_thread.len();
        log::warn!("Using {k_threads} threads for simulation");
        let core_ids = core_affinity::get_core_ids().filter(|ids| !ids.is_empty());
        let (ready_tx, ready_rx) = mpsc::sync_channel::<()>(k_threads);

        self.threads = per_thread
            .into_iter()
            .enumerate()
            .map(|(idx, owned_factories)| {
                let (work_tx, work_rx) =
                    mpsc::sync_channel::<WorkItem>((4 * owned_factories.len()).next_power_of_two());
                let result_tx = result_tx.clone();
                let ready_tx = ready_tx.clone();
                let services_clone = services.clone();
                let core = core_ids.as_ref().map(|ids| ids[idx % ids.len()]);
                let join = thread::spawn(move || {
                    let failure_tx = result_tx.clone();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        if let Some(core) = core {
                            if core_affinity::set_for_current(core) {
                                log::info!("Pinned worker {idx} to core {}", core.id);
                            } else {
                                log::debug!("Could not pin worker {idx} to core {}", core.id);
                            }
                        }
                        setup_services(services_clone.clone());
                        let executor = Rc::new(ExecutorState::new(services_clone, seed));
                        let owned_procs: Vec<(usize, ProcessSlot)> = owned_factories
                            .into_iter()
                            .map(|(pid, factory)| {
                                kv::set_seed(pid, seed + pid as u64); // Change seed a little bit and prevent resonance
                                (
                                    pid,
                                    ProcessSlot::new(
                                        pid,
                                        seed + pid as u64,
                                        executor.clone(),
                                        factory,
                                    ),
                                )
                            })
                            .collect();
                        ready_tx
                            .send(())
                            .expect("coordinator disconnected during worker initialization");
                        drop(ready_tx);
                        Self::do_work(work_rx, owned_procs, result_tx)
                    }));
                    if let Err(payload) = result {
                        let _ = failure_tx.send(Err(payload));
                        services::reset();
                    }
                });
                ThreadHandle { join, tx: work_tx }
            })
            .collect();
        drop(ready_tx);
        for _ in &self.threads {
            if ready_rx.recv().is_err() {
                match self.rx.recv() {
                    Ok(Err(payload)) => std::panic::resume_unwind(payload),
                    _ => panic!("worker thread exited during initialization"),
                }
            }
        }
    }

    fn do_work(
        work_rx: Receiver<WorkItem>,
        mut procs: Vec<(usize, ProcessSlot)>,
        result_tx: SyncSender<WorkerOutput>,
    ) {
        while let Ok(WorkItem {
            task_id,
            pidx,
            inputs,
            wakes,
        }) = work_rx.recv()
        {
            let (pid, ref mut proc) = procs[pidx];
            let outcome = proc.poll_once(task_id.0, inputs, wakes);
            result_tx
                .send(Ok(TaskResult {
                    id: task_id,
                    pid,
                    outcome,
                }))
                .expect("coordinator disconnected");
        }
        drop(procs);
        services::reset();
    }

    pub(crate) fn num_procs(&self) -> usize {
        self.num_procs
    }

    pub(crate) fn spawn_poll(
        &self,
        task_id: TaskId,
        pid: Pid,
        inputs: InputBatch,
        wakes: WakeBatch,
    ) {
        let k_threads = self.threads.len();

        let thread_idx = pid % k_threads;
        let pidx = pid / k_threads;

        self.threads[thread_idx]
            .tx
            .send(WorkItem {
                task_id,
                pidx,
                inputs,
                wakes,
            })
            .expect("worker thread has exited unexpectedly");
    }

    fn unwrap_output(output: WorkerOutput) -> TaskResult {
        match output {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }

    pub(crate) fn try_next_result(&self) -> Option<TaskResult> {
        self.rx.try_recv().ok().map(Self::unwrap_output)
    }

    pub(crate) fn next_result(&self) -> Result<TaskResult, RecvError> {
        self.rx.recv().map(Self::unwrap_output)
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        let handles: Vec<JoinHandle<()>> = self
            .threads
            .drain(..)
            .map(|h| {
                drop(h.tx);
                h.join
            })
            .collect();

        for h in handles {
            h.join().expect("worker thread panicked");
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Jiffies, LatencyDistribution, MessagePtr, Pid, Process, ProcessContext, ProcessEvent,
        Runner, Seed, SimulationBuilder, ThreadNumber, TimerId, services::kv,
    };

    const CONFIG: &str = "parallel_default_config";
    const INITIALIZED: &str = "parallel_default_initialized";
    const OBSERVED: &str = "parallel_default_observed";
    const PROCESS_COUNT: usize = 4;
    const BASE_SEED: Seed = 41;

    struct ReadsKvFromDefault {
        config: usize,
        seed: Seed,
    }

    impl Default for ReadsKvFromDefault {
        fn default() -> Self {
            kv::modify::<usize>(INITIALIZED, |initialized| *initialized += 1);
            Self {
                config: kv::get(CONFIG),
                seed: kv::seed(),
            }
        }
    }

    impl ReadsKvFromDefault {
        fn start(&mut self, ctx: &ProcessContext) {
            assert_eq!(ctx.kv_get::<usize>(INITIALIZED), PROCESS_COUNT);
            ctx.kv_modify::<Vec<(Pid, usize, Seed)>>(OBSERVED, |observed| {
                observed.push((ctx.pid(), self.config, self.seed));
            });
        }

        fn message(&mut self, _ctx: &ProcessContext, _from: Pid, _message: MessagePtr) {}

        fn timer(&mut self, _ctx: &ProcessContext, _id: TimerId) {}
    }
    impl Process for ReadsKvFromDefault {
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

    fn build_parallel_simulation() -> Runner {
        SimulationBuilder::new()
            .add_to_pool::<ReadsKvFromDefault>("pool", PROCESS_COUNT)
            .within_pool_latency(
                "pool",
                LatencyDistribution::Uniform {
                    low: Jiffies(1),
                    high: Jiffies(1),
                },
            )
            .time_budget(Jiffies(1))
            .seed(BASE_SEED)
            .par_sched(ThreadNumber::Specific(2))
            .build()
    }

    #[test]
    fn parallel_default_reads_kv_initialized_after_build() {
        let mut simulation = build_parallel_simulation();

        kv::set(CONFIG, 17_usize);
        kv::set(INITIALIZED, 0_usize);
        kv::set(OBSERVED, Vec::<(Pid, usize, Seed)>::new());

        simulation.run_full_budget();
        simulation.run_full_budget();

        let mut observed = kv::get::<Vec<(Pid, usize, Seed)>>(OBSERVED);
        observed.sort_unstable();
        assert_eq!(
            observed,
            (0..PROCESS_COUNT)
                .map(|pid| (pid, 17, BASE_SEED + pid as Seed))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn unstarted_parallel_simulation_drops_without_constructing_processes() {
        drop(build_parallel_simulation());
    }
}
