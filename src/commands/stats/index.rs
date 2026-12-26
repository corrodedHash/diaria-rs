use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, Weekday};

use crate::entry::repository::EntryMetadata;

pub const MAX_WEEKS: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Year(pub i32);

pub type YearWeekdayIndex = HashMap<(Year, Weekday), [u32; MAX_WEEKS]>;

pub struct CalendarYear {
    year: i32,
    first_week_monday: NaiveDate,
    week_count: usize,
}

impl CalendarYear {
    pub fn new(year: i32) -> Option<Self> {
        let first_day = NaiveDate::from_ymd_opt(year, 1, 1)?;
        let last_day = NaiveDate::from_ymd_opt(year, 12, 31)?;
        let first_week_monday = Self::iso_week_monday(first_day)?;
        let last_week_monday = Self::iso_week_monday(last_day)?;
        let span_weeks = usize::try_from(
            (last_week_monday - first_week_monday)
                .num_days()
                .checked_div(7)?,
        )
        .ok()?;
        let week_count = span_weeks.checked_add(1)?;
        if week_count > MAX_WEEKS {
            return None;
        }
        Some(Self {
            year,
            first_week_monday,
            week_count,
        })
    }

    pub const fn year(&self) -> i32 {
        self.year
    }

    pub const fn week_count(&self) -> usize {
        self.week_count
    }

    fn week_monday(&self, week_idx: usize) -> Option<NaiveDate> {
        let week_offset = i64::try_from(week_idx).ok()?.checked_mul(7)?;
        let delta = Duration::try_days(week_offset)?;
        self.first_week_monday.checked_add_signed(delta)
    }

    pub fn cell_date(&self, week_idx: usize, weekday: Weekday) -> Option<NaiveDate> {
        let weekday_offset = i64::from(weekday.number_from_monday() - 1);
        let week_offset = i64::try_from(week_idx).ok()?.checked_mul(7)?;
        let day_offset = week_offset.checked_add(weekday_offset)?;
        let delta = Duration::try_days(day_offset)?;
        self.first_week_monday.checked_add_signed(delta)
    }

    pub fn cell_belongs_to_year(&self, week_idx: usize, weekday: Weekday) -> bool {
        self.cell_date(week_idx, weekday)
            .is_some_and(|date| date.year() == self.year)
    }

    fn iso_week_monday(date: NaiveDate) -> Option<NaiveDate> {
        let days_since_monday = i64::from(date.weekday().num_days_from_monday());
        let delta = Duration::try_days(days_since_monday)?;
        date.checked_sub_signed(delta)
    }

    pub fn week_index_for_date(&self, date: NaiveDate) -> Option<usize> {
        let week_monday = Self::iso_week_monday(date)?;
        let idx = usize::try_from(
            (week_monday - self.first_week_monday)
                .num_days()
                .checked_div(7)?,
        )
        .ok()?;
        (idx < self.week_count).then_some(idx)
    }

    pub fn month_week_ranges(&self, n_weeks: usize) -> [(usize, usize); 12] {
        let mut ranges = [(usize::MAX, 0usize); 12];
        let Some(three_days) = Duration::try_days(3) else {
            return ranges;
        };
        for week_idx in 0..n_weeks.min(self.week_count) {
            let Some(monday) = self.week_monday(week_idx) else {
                continue;
            };
            let Some(thursday) = monday.checked_add_signed(three_days) else {
                continue;
            };
            if thursday.year() != self.year {
                continue;
            }
            let Ok(month) = usize::try_from(thursday.month0()) else {
                continue;
            };
            let Some(week) = week_idx.checked_add(1) else {
                continue;
            };
            if let Some(range) = ranges.get_mut(month) {
                range.0 = range.0.min(week);
                range.1 = range.1.max(week);
            }
        }
        ranges
    }
}

pub fn calendar_week_index(date: NaiveDate) -> Option<(CalendarYear, usize)> {
    let calendar_year = CalendarYear::new(date.year())?;
    let week = calendar_year.week_index_for_date(date)?;
    Some((calendar_year, week))
}

pub fn build_year_weekday_index(metadata: &[EntryMetadata]) -> YearWeekdayIndex {
    let mut index: YearWeekdayIndex = HashMap::new();
    for entry in metadata {
        let Some((calendar_year, week)) = calendar_week_index(entry.timestamp.date_naive()) else {
            continue;
        };
        let weekday = entry.timestamp.weekday();
        let slot = index
            .entry((Year(calendar_year.year()), weekday))
            .or_insert([0; MAX_WEEKS]);
        let size_kb =
            u32::try_from(entry.size.div_ceil(1024).min(u64::from(u32::MAX))).unwrap_or(u32::MAX);
        if let Some(cell) = slot.get_mut(week) {
            *cell = cell.saturating_add(size_kb);
        }
    }
    index
}

pub fn last_used_week(index: &YearWeekdayIndex, calendar_year: &CalendarYear) -> Option<usize> {
    let year_key = Year(calendar_year.year());
    for idx in (0..calendar_year.week_count()).rev() {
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
