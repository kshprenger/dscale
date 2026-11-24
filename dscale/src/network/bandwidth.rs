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

use std::ops::Add;

use crate::{MessagePtr, Pid, jiffy::Jiffies, topology::Topology};

/// Bandwidth unit consumed by simulation builder.
/// Represents bandwidth using bytes per virtual second constraint.
/// You should specify how much jiffies does one second contain using [`crate::SimulationBuilder::jiffies_per_second`].
/// By default convertion value is 1000 jiffies per second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerSecond {
    B(usize),
    Kb(usize),
    Mb(usize),
    Gb(usize),
}

impl PerSecond {
    const KB: usize = 1_000;
    const MB: usize = 1_000_000;
    const GB: usize = 1_000_000_000;

    fn to_bytes_per_second(self) -> usize {
        match self {
            PerSecond::B(b) => b,
            PerSecond::Kb(kb) => kb.saturating_mul(Self::KB),
            PerSecond::Mb(mb) => mb.saturating_mul(Self::MB),
            PerSecond::Gb(gb) => gb.saturating_mul(Self::GB),
        }
    }

    fn from_bytes_per_second(bytes: usize) -> Self {
        if bytes >= Self::GB && bytes % Self::GB == 0 {
            PerSecond::Gb(bytes / Self::GB)
        } else if bytes >= Self::MB && bytes % Self::MB == 0 {
            PerSecond::Mb(bytes / Self::MB)
        } else if bytes >= Self::KB && bytes % Self::KB == 0 {
            PerSecond::Kb(bytes / Self::KB)
        } else {
            PerSecond::B(bytes)
        }
    }

    fn to_bytes_per_jiffy(self, jiffies_per_second: usize) -> usize {
        self.to_bytes_per_second() / jiffies_per_second
    }
}

impl Add<PerSecond> for PerSecond {
    type Output = PerSecond;

    fn add(self, rhs: PerSecond) -> Self::Output {
        PerSecond::from_bytes_per_second(
            self.to_bytes_per_second()
                .saturating_add(rhs.to_bytes_per_second()),
        )
    }
}

/// Per-pool NIC bandwidth configuration.
#[derive(Clone, Copy, Default, Debug)]
pub enum BandwidthConfig {
    /// No bandwidth limit (only network links latency).
    #[default]
    Unbounded,

    /// Limits throughput to the given number of bytes per jiffy.
    Bounded {
        inbound: PerSecond,
        outbound: PerSecond,
    },
}

pub(crate) struct Bandwidth {
    in_bandwidth: Vec<usize>,
    out_bandwidth: Vec<usize>,
    in_passed: Vec<usize>,
    out_passed: Vec<usize>,
}

impl Bandwidth {
    pub(crate) fn new(topology: &Topology, jiffies_per_second: usize, proc_num: usize) -> Self {
        let (in_bandwidth, out_bandwidth) = (0..proc_num)
            .map(|pid| match topology.get_bandwidth(pid) {
                BandwidthConfig::Unbounded => (usize::MAX, usize::MAX),
                BandwidthConfig::Bounded { inbound, outbound } => (
                    inbound.to_bytes_per_jiffy(jiffies_per_second),
                    outbound.to_bytes_per_jiffy(jiffies_per_second),
                ),
            })
            .unzip();

        Self {
            in_bandwidth,
            out_bandwidth,
            in_passed: vec![0; proc_num],
            out_passed: vec![0; proc_num],
        }
    }

    #[inline]
    fn charge(
        passed: &mut usize,
        bandwidth: usize,
        message_size: usize,
        now: Jiffies,
    ) -> Option<Jiffies> {
        if bandwidth == usize::MAX {
            return None;
        }

        *passed = (*passed).max(now.0 * bandwidth) + message_size;

        let finish = *passed / bandwidth;
        (finish > now.0).then(|| Jiffies(finish - now.0))
    }

    #[inline]
    pub(crate) fn try_recv(
        &mut self,
        message: &MessagePtr,
        target: Pid,
        now: Jiffies,
    ) -> Option<Jiffies> {
        let bandwidth = self.in_bandwidth[target];
        if bandwidth == usize::MAX {
            return None;
        }
        Self::charge(
            &mut self.in_passed[target],
            bandwidth,
            message.virtual_size(),
            now,
        )
    }

    #[inline]
    pub(crate) fn try_send(
        &mut self,
        message: &MessagePtr,
        target: Pid,
        now: Jiffies,
    ) -> Option<Jiffies> {
        let bandwidth = self.out_bandwidth[target];
        if bandwidth == usize::MAX {
            return None;
        }
        Self::charge(
            &mut self.out_passed[target],
            bandwidth,
            message.virtual_size(),
            now,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unbounded_never_delays() {
        let mut passed = 0;
        assert_eq!(
            Bandwidth::charge(&mut passed, usize::MAX, 1_000_000, Jiffies(0)),
            None
        );
        assert_eq!(passed, 0, "unbounded charge must not mutate the counter");
    }

    #[test]
    fn single_message_within_budget_does_not_delay() {
        let mut passed = 0;
        // 10 bytes/jiffy budget, a message well under that budget drains
        // within the same jiffy it was sent.
        assert_eq!(Bandwidth::charge(&mut passed, 10, 5, Jiffies(0)), None);
    }

    #[test]
    fn oversized_message_is_delayed_by_exact_drain_time() {
        let mut passed = 0;
        // 100 bytes at 10 bytes/jiffy must take 10 jiffies to drain.
        let delay = Bandwidth::charge(&mut passed, 10, 100, Jiffies(0));
        assert_eq!(delay, Some(Jiffies(10)));
    }

    #[test]
    fn back_to_back_messages_are_serialized_not_overlapped() {
        let mut passed = 0;
        let bandwidth = 10;

        // First message: 50 bytes, finishes at jiffy 5.
        let first = Bandwidth::charge(&mut passed, bandwidth, 50, Jiffies(0));
        assert_eq!(first, Some(Jiffies(5)));

        // Second message arrives immediately after (still at jiffy 0) and
        // must queue behind the first: it can only start draining once the
        // link is free, so it finishes at jiffy 10, not jiffy 5.
        let second = Bandwidth::charge(&mut passed, bandwidth, 50, Jiffies(0));
        assert_eq!(second, Some(Jiffies(10)));
    }

    #[test]
    fn idle_link_does_not_bank_unused_capacity() {
        let mut passed = 0;
        let bandwidth = 10;

        // Charge once, then let the link sit idle for a long time.
        Bandwidth::charge(&mut passed, bandwidth, 50, Jiffies(0));
        let idle_now = Jiffies(1000);

        // A message arriving after a long idle period should be charged as
        // if starting fresh, not get a burst allowance from all the
        // bandwidth that went unused while idle.
        let delay = Bandwidth::charge(&mut passed, bandwidth, 100, idle_now);
        assert_eq!(delay, Some(Jiffies(10)));
    }

    #[test]
    fn sustained_rate_matches_configured_bandwidth() {
        let mut passed = 0;
        let bandwidth = 10;
        let jiffies = 1000;

        // Charging exactly `bandwidth` bytes every jiffy is the maximum
        // sustainable rate: each chunk still takes one jiffy to physically
        // drain, but that per-chunk delay must stay flat forever rather than
        // accumulating into an ever-growing backlog.
        for now in 0..jiffies {
            let delay = Bandwidth::charge(&mut passed, bandwidth, bandwidth, Jiffies(now));
            assert_eq!(
                delay,
                Some(Jiffies(1)),
                "at exactly the sustainable rate, delay should stay constant"
            );
        }
    }

    #[test]
    fn overload_delay_grows_with_backlog() {
        let mut passed = 0;
        let bandwidth = 10;

        // Push twice the sustainable rate every jiffy for a while and check
        // that the queueing delay grows roughly linearly with the backlog,
        // instead of staying flat or diverging.
        let mut last_delay = Jiffies(0);
        for now in 0..10 {
            let delay =
                Bandwidth::charge(&mut passed, bandwidth, bandwidth * 2, Jiffies(now)).unwrap();
            assert!(
                delay >= last_delay,
                "backlog should never shrink under sustained overload"
            );
            last_delay = delay;
        }
    }

    #[test]
    fn per_pid_counters_are_independent() {
        let mut a_passed = 0;
        let mut b_passed = 0;
        let bandwidth = 10;

        // Saturate pid A's counter.
        Bandwidth::charge(&mut a_passed, bandwidth, 1000, Jiffies(0));

        // pid B, sharing the same rate but a separate counter, should be
        // unaffected by A's backlog: a small message well under the
        // per-jiffy budget should not be delayed.
        let delay = Bandwidth::charge(&mut b_passed, bandwidth, 5, Jiffies(0));
        assert_eq!(delay, None);
    }

    #[test]
    fn mixed_units_exact() {
        assert_eq!(PerSecond::Mb(1) + PerSecond::Kb(500), PerSecond::Kb(1_500));
        assert_eq!(PerSecond::Kb(999) + PerSecond::B(1_000), PerSecond::Mb(1));
        assert_eq!(
            PerSecond::Gb(1) + PerSecond::B(1),
            PerSecond::B(1_000_000_001)
        );
    }

    #[test]
    fn zero() {
        assert_eq!(PerSecond::Mb(0) + PerSecond::B(0), PerSecond::B(0));
    }
}
