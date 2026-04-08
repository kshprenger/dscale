use std::cell::Cell;

use log::debug;

use crate::Jiffies;

thread_local! {
     static GLOBAL_CLOCK: Cell<usize> = Cell::new(0);
}

pub(crate) fn fast_forward_clock(future: Jiffies) {
    let present = Jiffies(GLOBAL_CLOCK.replace(future.0));
    debug_assert!(present <= future, "Future < Present");
    debug!("Global time now: {future}");
}

pub(crate) fn global_now() -> Jiffies {
    Jiffies(GLOBAL_CLOCK.get())
}

pub(crate) fn reset() {
    GLOBAL_CLOCK.take();
}
