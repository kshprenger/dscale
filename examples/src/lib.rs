#![allow(non_snake_case)]

pub mod bandwidth;
pub mod broadcast;
pub mod heavy_broadcast;
pub mod multidc_pingpong;
pub mod ring;
pub mod timers;

pub const PING_POOL: &str = "pingers";
pub const PONG_POOL: &str = "pongers";
pub const SEND_POOL: &str = "senders";
pub const RECV_POOL: &str = "receivers";
pub const SOME_POOL: &str = "some_pool";
pub const WORK_DURATION: &str = "work_duration";
pub const KEY_MESSAGES_RECEIVED: &str = "messages_received";
