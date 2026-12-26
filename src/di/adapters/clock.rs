use chrono::{DateTime, Local};

use crate::util::clock::Clock;

pub(in crate::di) struct SystemClock;

#[allow(
    clippy::disallowed_methods,
    reason = "clock adapter is the single production source of wall-clock time"
)]
impl Clock for SystemClock {
    fn now(&self) -> DateTime<Local> {
        Local::now()
    }
}
