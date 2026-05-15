use crate::{Jiffies, MessagePtr, Pid, TimerId, destination::Destination};

// Produced by processes
pub(crate) enum IngestableEvents {
    Message {
        source: Pid,
        destination: Destination,
        message: MessagePtr,
    },
    Timer {
        pid: Pid,
        id: TimerId,
        fire_after: Jiffies,
    },
}
