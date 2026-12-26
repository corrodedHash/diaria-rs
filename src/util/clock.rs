use chrono::{DateTime, Local};

#[mockall::automock]
pub trait Clock {
    fn now(&self) -> DateTime<Local>;
}
