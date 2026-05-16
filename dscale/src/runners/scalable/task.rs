use std::cmp::Reverse;

use crate::{
    Jiffies, services::process_access::IngestableEventBatch, runners::scalable::lazy_heap::LazyHeap,
};

pub(crate) type TaskId = (Jiffies, usize);

// Sorting by arrival time, then by id
pub(super) type TaskIndex = LazyHeap<Reverse<TaskId>>;

pub(crate) struct TaskResult {
    pub(crate) id: TaskId,
    pub(crate) pid: usize,
    pub(crate) events: IngestableEventBatch,
}
