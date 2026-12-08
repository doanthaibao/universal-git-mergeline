//! Wording for how long ago something happened.

/// Describes `then` relative to `now`, both in seconds since the Unix epoch.
pub fn ago(now: i64, then: i64) -> String {
    let seconds = (now - then).max(0);
    let (count, unit) = match seconds {
        0..60 => return "just now".to_string(),
        60..3_600 => (seconds / 60, "minute"),
        3_600..86_400 => (seconds / 3_600, "hour"),
        86_400..604_800 => (seconds / 86_400, "day"),
        604_800..2_629_800 => (seconds / 604_800, "week"),
        2_629_800..31_557_600 => (seconds / 2_629_800, "month"),
        _ => (seconds / 31_557_600, "year"),
    };
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural} ago")
}

#[cfg(test)]
mod tests {
    use super::ago;

    #[test]
    fn picks_the_largest_whole_unit() {
        assert_eq!(ago(100, 100), "just now");
        assert_eq!(ago(100, 200), "just now", "a clock skewed into the future");
        assert_eq!(ago(60, 0), "1 minute ago");
        assert_eq!(ago(7_200, 0), "2 hours ago");
        assert_eq!(ago(86_400 * 3, 0), "3 days ago");
        assert_eq!(ago(604_800 * 2, 0), "2 weeks ago");
        assert_eq!(ago(2_629_800 * 5, 0), "5 months ago");
        assert_eq!(ago(31_557_600 * 2, 0), "2 years ago");
    }
}
