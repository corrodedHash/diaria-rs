use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, Weekday};

use crate::entry::repository::EntryMetadata;

pub const MAX_WEEKS: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Year(pub i32);

pub type YearWeekdayIndex = HashMap<(Year, Weekday), [u32; MAX_WEEKS]>;

#[allow(
    clippy::expect_used,
    reason = "weekday offsets are 0..=6 and entry dates stay within chrono's date range"
)]
fn iso_week_monday(date: NaiveDate) -> NaiveDate {
    let days_since_monday = i64::from(date.weekday().num_days_from_monday());
    date.checked_sub_signed(Duration::days(days_since_monday))
        .expect("Monday of an entry date is within chrono's date range")
}

#[allow(
    clippy::expect_used,
    reason = "calendar years come from chrono dates, so January 1 and December 31 are valid"
)]
fn first_week_monday(year: i32) -> NaiveDate {
    let jan_1 = NaiveDate::from_ymd_opt(year, 1, 1).expect("calendar year has a valid January 1");
    iso_week_monday(jan_1)
}

#[allow(
    clippy::expect_used,
    reason = "a calendar year spans at most 53 ISO weeks, so the count is a small non-negative integer"
)]
pub fn n_calendar_weeks(year: i32) -> usize {
    let first = first_week_monday(year);
    let dec_31 =
        NaiveDate::from_ymd_opt(year, 12, 31).expect("calendar year has a valid December 31");
    let last = iso_week_monday(dec_31);
    let weeks = (last - first).num_days() / 7 + 1;
    usize::try_from(weeks).expect("calendar week count is non-negative")
}

#[allow(
    clippy::expect_used,
    reason = "an entry's calendar year starts on or before its ISO week Monday, so the week index is non-negative"
)]
fn calendar_week_index(date: NaiveDate) -> (i32, usize) {
    let cy = date.year();
    let first = first_week_monday(cy);
    let week_monday = iso_week_monday(date);
    let idx = usize::try_from((week_monday - first).num_days() / 7)
        .expect("calendar week index is non-negative");
    (cy, idx)
}

#[allow(
    clippy::expect_used,
    reason = "week indices are bounded by n_calendar_weeks (at most 53), so offsets fit i64, Duration, and chrono's date range"
)]
pub fn cell_date(year: i32, week_idx: usize, weekday: Weekday) -> NaiveDate {
    let first = first_week_monday(year);
    let weekday_offset = i64::from(weekday.number_from_monday() - 1);
    let week_offset = i64::try_from(week_idx)
        .expect("week index fits in i64")
        .checked_mul(7)
        .expect("week offset fits in i64");
    let delta =
        Duration::try_days(week_offset + weekday_offset).expect("cell day offset fits in Duration");
    first
        .checked_add_signed(delta)
        .expect("cell date stays within chrono's date range")
}

pub fn cell_belongs_to_year(year: i32, week_idx: usize, weekday: Weekday) -> bool {
    cell_date(year, week_idx, weekday).year() == year
}

#[allow(
    clippy::expect_used,
    reason = "week indices are bounded by n_calendar_weeks (at most 53), so offsets fit i64, Duration, and month indices are 0..=11"
)]
pub fn month_week_ranges(year: i32, n_weeks: usize) -> [(usize, usize); 12] {
    let mut ranges = [(usize::MAX, 0usize); 12];
    let first = first_week_monday(year);
    for week_idx in 0..n_weeks {
        let week_offset = i64::try_from(week_idx)
            .expect("week index fits in i64")
            .checked_mul(7)
            .expect("week offset fits in i64");
        let delta = Duration::try_days(week_offset).expect("week offset fits in Duration");
        let monday = first
            .checked_add_signed(delta)
            .expect("week Monday stays within chrono's date range");
        let thursday = monday
            .checked_add_signed(Duration::days(3))
            .expect("Thursday stays within chrono's date range");
        if thursday.year() != year {
            continue;
        }
        let month = usize::try_from(thursday.month0()).expect("month index is 0..=11");
        let week = week_idx + 1;
        if let Some(range) = ranges.get_mut(month) {
            range.0 = range.0.min(week);
            range.1 = range.1.max(week);
        }
    }
    ranges
}

#[allow(
    clippy::expect_used,
    reason = "entry sizes are clamped to u32::MAX kilobytes before conversion"
)]
pub fn build_year_weekday_index(metadata: &[EntryMetadata]) -> YearWeekdayIndex {
    let mut index: YearWeekdayIndex = HashMap::new();
    for entry in metadata {
        let (year, week) = calendar_week_index(entry.timestamp.date_naive());
        let weekday = entry.timestamp.weekday();
        let slot = index.entry((Year(year), weekday)).or_insert([0; MAX_WEEKS]);
        let size_kb = u32::try_from(entry.size.div_ceil(1024).min(u64::from(u32::MAX)))
            .expect("size is clamped to fit in u32");
        if let Some(cell) = slot.get_mut(week) {
            *cell = cell.saturating_add(size_kb);
        }
    }
    index
}

pub fn last_used_week(index: &YearWeekdayIndex, year: i32) -> Option<usize> {
    let n_weeks = n_calendar_weeks(year);
    let year_key = Year(year);
    for idx in (0..n_weeks).rev() {
        for weekday in &WEEKDAY_LIST {
            if let Some(line) = index.get(&(year_key, *weekday))
                && line.get(idx).is_some_and(|&value| value > 0)
            {
                return Some(idx + 1);
            }
        }
    }
    None
}

pub fn year_span(metadata: &[EntryMetadata]) -> Option<(i32, i32)> {
    let earliest = metadata.iter().map(|x| x.timestamp.year()).min()?;
    let latest = metadata.iter().map(|x| x.timestamp.year()).max()?;
    Some((earliest, latest))
}

pub const WEEKDAY_LIST: [Weekday; 7] = [
    Weekday::Mon,
    Weekday::Tue,
    Weekday::Wed,
    Weekday::Thu,
    Weekday::Fri,
    Weekday::Sat,
    Weekday::Sun,
];
