use crate::{Jiffies, MessagePtr, Rank, TimerId, destination::Destination};

// Produces by processes
#[derive(Clone)]
pub(crate) enum InjestableEvents {
    NetworkEvent {
        source: Rank,
        destination: Destination,
        message: MessagePtr,
    },
    TimerEvent {
        rank: Rank,
        id: TimerId,
        fire_after: Jiffies,
    },
}
