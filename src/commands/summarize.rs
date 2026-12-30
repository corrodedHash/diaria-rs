use chrono::NaiveDate;
use zeroize::Zeroizing;

use crate::entry::{decode, key_manager::DiariaKeyManager, repository::DiariaEntryRepository};
use crate::util::clock::Clock;
use crate::util::stdout_printer::UserOutput;

const SUMMARY_OFFSET_DAYS: [i64; 8] = [1, 7, 30, 365, 365 * 2, 365 * 4, 365 * 8, 365 * 16];

/// Summary offsets are calendar-day offsets from `today.date_naive()`, not
/// elapsed 24-hour durations. Subtracting durations from a zoned timestamp
/// could shift the selected calendar date across a DST transition.
fn summary_dates(today: NaiveDate) -> [NaiveDate; 8] {
    SUMMARY_OFFSET_DAYS.map(|days| today - chrono::Duration::days(days))
}

pub struct Command {
    repository: Box<dyn DiariaEntryRepository>,
    key_manager: Box<dyn DiariaKeyManager>,
    user_output: Box<dyn UserOutput>,
    clock: Box<dyn Clock>,
}

impl Command {
    pub fn new(
        repository: Box<dyn DiariaEntryRepository>,
        key_manager: Box<dyn DiariaKeyManager>,
        user_output: Box<dyn UserOutput>,
        clock: Box<dyn Clock>,
    ) -> Self {
        Self {
            repository,
            key_manager,
            user_output,
            clock,
        }
    }

    pub fn execute(&self) -> Result<(), Box<dyn std::error::Error>> {
        let version = self.key_manager.load_manifest_version()?;

        let salt = self.key_manager.load_symmetric_key()?;
        let private_keys = self.key_manager.load_private_keys(version)?;
        let today = self.clock.now().date_naive();

        let entries = self.repository.list_entries();
        for offset_date in summary_dates(today) {
            let date_str = offset_date.format("%Y-%m-%d").to_string();

            for path in &entries {
                if let Some(name) = path.file_name()
                    && let Some(name_str) = name.to_str()
                    && name_str.contains(&date_str)
                {
                    let data = self.repository.read_entry(path)?;
                    let plaintext = decode(&private_keys, &data, &salt)?;
                    let message = Zeroizing::from(format!(
                        "=== Entry from {} ===\n{}\n",
                        date_str,
                        plaintext.as_str()
                    ));
                    self.user_output.print(message.as_str());
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions may unwrap/expect")]

    use super::*;
    use crate::entry::key_manager::MockDiariaKeyManager;
    use crate::entry::repository::MockDiariaEntryRepository;
    use crate::entry::version01::generate_keypair;
    use crate::entry::{PrivateKeys, PublicKey, SymmetricKey, encode};
    use crate::manifest::VaultVersion;
    use crate::util::clock::MockClock;
    use crate::util::stdout_printer::MockUserOutput;
    use chrono::{Local, TimeZone as _};
    use std::path::PathBuf;

    fn fixed_now() -> chrono::DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 6, 21, 12, 0, 0)
            .single()
            .expect("fixed test timestamp is unambiguous")
    }

    /// `summarize` selects entries whose filename carries a date exactly
    /// now-{1,7,30,…} days old, then decrypts and prints them. Given one entry
    /// dated seven days ago (a real offset) and one dated far outside any
    /// window, only the former may be read and printed.
    #[test]
    fn decodes_only_entries_dated_at_a_summary_offset() {
        const MATCHING_PLAINTEXT: &str = "the entry from seven days ago";
        let (private_key, public_key) = generate_keypair();
        let salt: SymmetricKey = [7u8; 32];

        let encoded =
            encode(&PublicKey::V1(public_key), MATCHING_PLAINTEXT, &salt).expect("encode");

        let seven_days_ago = (fixed_now().date_naive() - chrono::Duration::days(7))
            .format("%Y-%m-%d")
            .to_string();
        let matching = PathBuf::from(format!("{seven_days_ago}T12:00:00.diaria"));
        let non_matching = PathBuf::from("2000-01-01T00:00:00.diaria");

        let entries = vec![matching.clone(), non_matching];
        let mut repo = MockDiariaEntryRepository::new();
        repo.expect_list_entries().return_once(move || entries);
        repo.expect_read_entry()
            .withf(move |p| p == matching.as_path())
            .times(1)
            .returning(move |_| Ok(encoded.clone()));

        let mut key_manager = MockDiariaKeyManager::new();
        key_manager
            .expect_load_manifest_version()
            .returning(|| Ok(VaultVersion::V1));
        key_manager
            .expect_load_symmetric_key()
            .returning(move || Ok(salt));
        key_manager
            .expect_load_private_keys()
            .withf(|version| *version == VaultVersion::V1)
            .returning(move |_| Ok(PrivateKeys::V1(Zeroizing::new(*private_key.as_bytes()))));

        let mut clock = MockClock::new();
        clock.expect_now().returning(fixed_now);

        let mut user_output = MockUserOutput::new();
        user_output
            .expect_print()
            .withf(|text| text.contains(MATCHING_PLAINTEXT))
            .times(1)
            .return_const(());

        Command::new(
            Box::new(repo),
            Box::new(key_manager),
            Box::new(user_output),
            Box::new(clock),
        )
        .execute()
        .expect("summarize should succeed");
    }

    #[test]
    fn summary_dates_are_calendar_day_offsets_across_year_and_dst_boundaries() {
        let new_year = NaiveDate::from_ymd_opt(2026, 1, 1).expect("valid date");
        let [one_day, seven_days, thirty_days, year, ..] = super::summary_dates(new_year);
        assert_eq!(
            one_day,
            NaiveDate::from_ymd_opt(2025, 12, 31).expect("valid date")
        );
        assert_eq!(
            seven_days,
            NaiveDate::from_ymd_opt(2025, 12, 25).expect("valid date")
        );
        assert_eq!(
            thirty_days,
            NaiveDate::from_ymd_opt(2025, 12, 2).expect("valid date")
        );
        assert_eq!(
            year,
            NaiveDate::from_ymd_opt(2025, 1, 1).expect("valid date")
        );

        let around_dst = NaiveDate::from_ymd_opt(2026, 3, 30).expect("valid date");
        let [dst_one, dst_seven, ..] = super::summary_dates(around_dst);
        assert_eq!(
            dst_one,
            NaiveDate::from_ymd_opt(2026, 3, 29).expect("valid date")
        );
        assert_eq!(
            dst_seven,
            NaiveDate::from_ymd_opt(2026, 3, 23).expect("valid date")
        );
    }
}
