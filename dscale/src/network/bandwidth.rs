use crate::{Pid, jiffy::Jiffies};

/// Per-process NIC bandwidth configuration.
#[derive(Clone, Copy, Default)]
pub enum BandwidthConfig {
    /// No bandwidth limit (only network links latency).
    #[default]
    Unbounded,

    /// Limits throughput to the given number of bytes per jiffy.
    Bounded { inbound: usize, outbound: usize },
}

pub(crate) struct Bandwidth {
    in_bandwidth: usize,
    out_bandwidth: usize,
    in_pased: Vec<usize>,
    out_pased: Vec<usize>,
}

impl Bandwidth {
    pub(crate) fn new(bandwidth_type: BandwidthConfig, proc_num: usize) -> Self {
        let (in_bandwidth, out_bandwidth) = match bandwidth_type {
            BandwidthConfig::Unbounded => (usize::MAX, usize::MAX),
            BandwidthConfig::Bounded { inbound, outbound } => (inbound, outbound),
        };

        Self {
            in_bandwidth,
            out_bandwidth,
            in_pased: vec![0; proc_num],
            out_pased: vec![0; proc_num],
        }
    }

    pub(crate) fn try_recv(
        &mut self,
        message_size: usize,
        target: Pid,
        now: Jiffies,
    ) -> Option<Jiffies> {
        if self.in_bandwidth == usize::MAX {
            return None;
        }

        let new_total = self.in_pased[target] + message_size;

        if new_total > now.0 * self.in_bandwidth {
            return Some(Jiffies(new_total / self.in_bandwidth));
        }

        None
    }

    pub(crate) fn try_send(
        &mut self,
        message_size: usize,
        target: Pid,
        now: Jiffies,
    ) -> Option<Jiffies> {
        if self.out_bandwidth == usize::MAX {
            return None;
        }

        let new_total = self.out_pased[target] + message_size;

        if new_total > now.0 * self.out_bandwidth {
            return Some(Jiffies(new_total / self.out_bandwidth));
        }

        None
    }

    pub(crate) fn add_in_passed(&mut self, how_much: usize, target: Pid) {
        self.in_pased[target] += how_much
    }

    pub(crate) fn add_out_passed(&mut self, how_much: usize, target: Pid) {
        self.out_pased[target] += how_much
    }
}
