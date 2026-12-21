use chrono::{DateTime, Local};

#[mockall::automock]
pub trait Clock {
    fn now(&self) -> DateTime<Local>;
}

pub struct SystemClock;

#[allow(
    clippy::disallowed_methods,
    reason = "clock adapter is the single production source of wall-clock time"
)]
impl Clock for SystemClock {
    fn now(&self) -> DateTime<Local> {
        Local::now()
    }
}
