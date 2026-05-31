use crate::{Jiffies, MessagePtr, TimerId, destination::Destination};

// Produced by processes
#[derive(Debug)]
pub(crate) enum IngestableEvents {
    Message {
        destination: Destination,
        message: MessagePtr,
    },
    Timer {
        id: TimerId,
        fire_after: Jiffies,
    },
}
