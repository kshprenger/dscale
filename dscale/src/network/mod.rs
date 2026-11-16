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

mod bandwidth;
mod latency;

use std::sync::Arc;

pub use bandwidth::BandwidthConfig;
pub use bandwidth::PerSecond;
pub use latency::LatencyDistribution;
pub(crate) use latency::PreparedLatency;

use crate::GLOBAL_POOL;
use crate::Jiffies;
use crate::MessagePtr;
use crate::Pid;

use crate::events::MessageState;
use crate::events::PidEvent;
use crate::events::TimedEvent;
use crate::network::bandwidth::Bandwidth;
use crate::network::latency::Latency;
use crate::random::Randomizer;
use crate::random::Seed;
use crate::topology::Topology;

pub(crate) struct Network {
    bandwidth: Option<Bandwidth>,
    latency: Latency,
}

impl Network {
    pub(crate) fn new(seed: Seed, topology: Arc<Topology>, jiffies_per_second: usize) -> Self {
        let proc_num = topology.list_pool(GLOBAL_POOL).len();
        Self {
            latency: Latency::new(Randomizer::new(seed), topology.clone()),
            bandwidth: (0..proc_num)
                .any(|pid| matches!(topology.get_bandwidth(pid), BandwidthConfig::Bounded { .. }))
                .then(|| Bandwidth::new(&topology, jiffies_per_second, proc_num)),
        }
    }
}

impl Network {
    pub(crate) fn is_unbounded(&self) -> bool {
        self.bandwidth.is_none()
    }

    #[inline(always)]
    pub(crate) fn propagation_delay(&mut self, source: Pid, target: Pid) -> Jiffies {
        self.latency.random_latency(source, target)
    }

    #[inline(always)]
    pub(crate) fn send(
        &mut self,
        now: Jiffies,
        source: Pid,
        target: Pid,
        message: MessagePtr,
    ) -> TimedEvent {
        let send_delay = self
            .bandwidth
            .as_mut()
            .and_then(|bandwidth| bandwidth.try_send(message.virtual_size(), source, now));
        let (state, delay) = match send_delay {
            None => {
                // If message passed send bandwidth constraint
                // we can schedule it in AwaitLatency state immediately.
                (
                    MessageState::AwaitLatency,
                    self.propagation_delay(source, target),
                )
            }
            Some(delay) => (MessageState::AwaitSendBandwidth, delay),
        };
        PidEvent::Message {
            source,
            message,
            state,
        }
        .at(target, now + delay)
    }

    #[inline(always)]
    pub(crate) fn advance_message(
        &mut self,
        now: Jiffies,
        source: Pid,
        target: Pid,
        message: &MessagePtr,
        state: &mut MessageState,
    ) -> Option<Jiffies> {
        let (next, delay) = match state {
            MessageState::AwaitSendBandwidth => (
                MessageState::AwaitLatency,
                self.propagation_delay(source, target),
            ),
            MessageState::AwaitLatency => (
                MessageState::AwaitRecvBandwidth,
                self.bandwidth
                    .as_mut()?
                    .try_recv(message.virtual_size(), target, now)?,
            ),
            MessageState::AwaitRecvBandwidth => return None,
        };
        *state = next;
        Some(delay)
    }
}
