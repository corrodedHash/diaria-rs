use std::fmt::Write;

use chrono::{Datelike, NaiveDate, Weekday};
use dialoguer::console;

use super::heatmap::Heatmap;
use super::index::{CalendarYear, MAX_WEEKS, WEEKDAY_LIST, Year, YearWeekdayIndex, last_used_week};

const MONTH_ABBR: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn year_block(
    index: &YearWeekdayIndex,
    heatmap: &Heatmap,
    year: i32,
    today: NaiveDate,
) -> String {
    let Some(calendar_year) = CalendarYear::new(year) else {
        return String::new();
    };
    if last_used_week(index, &calendar_year).is_none() {
        return String::new();
    }
    let n_weeks = calendar_year.week_count();
    let mut block = String::new();
    let _ = writeln!(block, "{}", year_header_line(&calendar_year));
    let _ = writeln!(block, "{}", month_header_line(&calendar_year, n_weeks));
    for weekday in &WEEKDAY_LIST {
        let data = weekday_line(index, heatmap, &calendar_year, *weekday, today);
        let _ = writeln!(block, "{weekday} {data}");
    }
    block
}

pub(super) fn year_header_line(calendar_year: &CalendarYear) -> String {
    let year_str = calendar_year.year().to_string();
    let total_width = calendar_year.week_count() * 3;
    let padding = total_width.saturating_sub(year_str.len());
    let left = padding / 2;
    let right = padding - left;
    format!("{}{}{}", " ".repeat(left), year_str, " ".repeat(right))
}

pub(super) fn month_header_line(calendar_year: &CalendarYear, n_weeks: usize) -> String {
    let ranges = calendar_year.month_week_ranges(n_weeks);
    let total_width = n_weeks * 3;
    let mut line = String::new();
    for (abbr, &(first_week, last_week)) in MONTH_ABBR.iter().zip(ranges.iter()) {
        if first_week > last_week {
            continue;
        }
        let midpoint = usize::midpoint(first_week, last_week);
        let pos = midpoint.saturating_sub(1).saturating_mul(3);
        let start = if pos + abbr.len() > total_width {
            total_width.saturating_sub(abbr.len())
        } else {
            pos
        };
        while line.len() < start {
            line.push(' ');
        }
        line.push_str(abbr);
    }
    while line.len() < total_width {
        line.push(' ');
    }
    line
}

fn weekday_line(
    index: &YearWeekdayIndex,
    heatmap: &Heatmap,
    calendar_year: &CalendarYear,
    weekday: Weekday,
    today: NaiveDate,
) -> String {
    let line = index
        .get(&(Year(calendar_year.year()), weekday))
        .unwrap_or(&[0u32; MAX_WEEKS]);
    let mut output = String::new();
    for week_num in 1..=calendar_year.week_count() {
        let week_idx = week_num - 1;
        if !calendar_year.cell_belongs_to_year(week_idx, weekday) {
            output.push_str("   ");
            continue;
        }
        let count = line.get(week_idx).copied().unwrap_or(0);
        if let Some((bg, fg, text)) = heatmap.cell(count) {
            let _ = write!(output, "{}", console::style(text).bg(bg).fg(fg));
        } else {
            let Some(cell_date) = calendar_year.cell_date(week_idx, weekday) else {
                output.push_str("   ");
                continue;
            };
            if cell_date > today && cell_date.year() == today.year() {
                output.push_str("   ");
            } else {
                let bg = Heatmap::empty_cell_bg();
                let _ = write!(output, "{}", console::style("   ").bg(bg));
            }
        }
    }
    output
}
