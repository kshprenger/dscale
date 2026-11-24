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

pub(crate) mod compact;
pub(crate) mod destination;
pub(crate) use compact::CompactEvent;
pub(crate) use destination::Destination;

use std::{cmp::Reverse, collections::BinaryHeap};

use crate::{Jiffies, MessagePtr, Pid, TimerId};

#[derive(Debug)]
pub(crate) enum MessageState {
    AwaitSendBandwidth,
    AwaitLatency,
    AwaitRecvBandwidth,
}

#[derive(Debug)]
pub(crate) enum Event {
    Fault(FaultEvent),
    Pid { pid: Pid, event: PidEvent },
}

#[derive(Debug)]
pub(crate) enum FaultEvent {
    BreakLink { pid1: Pid, pid2: Pid },
    RestoreLink { pid1: Pid, pid2: Pid },
    Isolate { pid: Pid },
    FinishIsolation { pid: Pid },
}

#[derive(Debug)]
pub(crate) enum PidEvent {
    Start,
    Message {
        source: Pid,
        message: MessagePtr,
        state: MessageState,
    },
    Timer {
        id: TimerId,
    },
}

impl PidEvent {
    pub(crate) fn at(self, pid: Pid, invocation_time: Jiffies) -> TimedEvent {
        TimedEvent {
            invocation_time,
            event: Event::Pid { pid, event: self },
        }
    }
}

#[derive(Debug)]
pub(crate) struct TimedEvent {
    pub(crate) invocation_time: Jiffies,
    pub(crate) event: Event,
}

impl PartialEq for TimedEvent {
    fn eq(&self, other: &Self) -> bool {
        self.invocation_time.eq(&other.invocation_time)
    }
}

impl Eq for TimedEvent {}

impl PartialOrd for TimedEvent {
    fn ge(&self, other: &Self) -> bool {
        self.invocation_time.ge(&other.invocation_time)
    }
    fn le(&self, other: &Self) -> bool {
        self.invocation_time.le(&other.invocation_time)
    }
    fn gt(&self, other: &Self) -> bool {
        self.invocation_time.gt(&other.invocation_time)
    }
    fn lt(&self, other: &Self) -> bool {
        self.invocation_time.lt(&other.invocation_time)
    }
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        self.invocation_time.partial_cmp(&other.invocation_time)
    }
}

impl Ord for TimedEvent {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.invocation_time.cmp(&other.invocation_time)
    }
}

pub(crate) type EventQueue = BinaryHeap<Reverse<TimedEvent>>;
