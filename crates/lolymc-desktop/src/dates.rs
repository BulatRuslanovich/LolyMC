//! Display dates in the system time zone. Storage uses UTC seconds.
use jiff::{Timestamp, Zoned, tz::TimeZone};
use std::time::{SystemTime, UNIX_EPOCH};

fn render(seconds: u64, zone: TimeZone, pattern: &str) -> Option<String> {
    let stamp = Timestamp::from_second(seconds.try_into().ok()?).ok()?;
    Some(stamp.to_zoned(zone).strftime(pattern).to_string())
}

fn catalog_date(seconds: u64, pattern: &str) -> String {
    // The catalog uses zero for unavailable file times.
    if seconds != 0
        && let Some(date) = render(seconds, TimeZone::system(), pattern)
    {
        return date;
    }
    tr!(dates_unknown_date).into()
}

pub fn world(seconds: u64) -> String {
    catalog_date(seconds, "%d.%m.%Y  %H:%M")
}

pub fn trash(seconds: u64) -> String {
    catalog_date(seconds, tr!(dates_y_m_d_at_h))
}

pub fn log_prefix(modified: Option<SystemTime>) -> String {
    modified
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .and_then(|age| render(age.as_secs(), TimeZone::system(), "%d.%m.%Y %H:%M   ·   "))
        .unwrap_or_default()
}

pub fn log_name() -> String {
    Zoned::now()
        .strftime("LolyMC-%Y%m%d-%H%M%S.txt")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::tz;
    use std::time::Duration;

    #[test]
    fn catalog_and_log_handle_missing_or_invalid_dates() {
        for seconds in [0, i64::MAX as u64, u64::MAX] {
            assert_eq!(world(seconds), "Дата неизвестна");
            assert_eq!(trash(seconds), "Дата неизвестна");
        }
        assert_eq!(log_prefix(None), "");
        assert_eq!(log_prefix(Some(UNIX_EPOCH - Duration::from_secs(1))), "");
        assert!(log_prefix(Some(UNIX_EPOCH)).ends_with("   ·   "));
    }

    #[test]
    fn calendar_date_follows_the_local_offset_at_midnight() {
        let zone = TimeZone::fixed(tz::offset(3));
        assert_eq!(
            render(23 * 3600 + 300, zone, "%d.%m.%Y в %H:%M").as_deref(),
            Some("02.01.1970 в 02:05")
        );
    }

    #[test]
    fn exported_log_name_uses_portable_filename_characters() {
        let name = log_name();
        let stamp = name
            .strip_prefix("LolyMC-")
            .unwrap()
            .strip_suffix(".txt")
            .unwrap();
        let (day, time) = stamp.split_once('-').unwrap();
        assert_eq!((day.len(), time.len()), (8, 6));
        assert!(day.bytes().chain(time.bytes()).all(|b| b.is_ascii_digit()));
    }
}
