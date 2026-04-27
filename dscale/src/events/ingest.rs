use crate::{Jiffies, MessagePtr, Pid, TimerId, destination::Destination};

// Produces by processes
#[derive(Clone)]
pub(crate) enum InjestableEvents {
    NetworkEvent {
        source: Pid,
        destination: Destination,
        message: MessagePtr,
    },
    TimerEvent {
        pid: Pid,
        id: TimerId,
        fire_after: Jiffies,
    },
}
