use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    message: String,
}

impl ParseError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ParseError {}

pub type Result<T> = std::result::Result<T, ParseError>;

pub fn parse_size_bytes(value: &str) -> Result<u64> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ParseError::new("empty size"));
    }

    let (digits, unit) = value.split_at(
        value
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(value.len()),
    );
    let number: u64 = digits
        .parse()
        .map_err(|_| ParseError::new(format!("invalid number in size: '{digits}'")))?;
    let multiplier: u64 = match unit.to_ascii_uppercase().as_str() {
        "" | "B" | "C" => 1,
        "K" | "KB" | "KIB" => 1024,
        "M" | "MB" | "MIB" => 1024 * 1024,
        "G" | "GB" | "GIB" => 1024 * 1024 * 1024,
        "T" | "TB" | "TIB" => 1024 * 1024 * 1024 * 1024,
        other => return Err(ParseError::new(format!("unknown size unit: '{other}'"))),
    };
    number
        .checked_mul(multiplier)
        .ok_or_else(|| ParseError::new("size overflow"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeFilter {
    Greater(u64),
    Less(u64),
    Exact(u64),
}

impl SizeFilter {
    pub fn parse(value: &str) -> Result<Self> {
        let value = value.trim();
        if value.is_empty() {
            return Err(ParseError::new("empty size filter"));
        }
        let (prefix, rest) = if let Some(rest) = value.strip_prefix('+') {
            ('+', rest)
        } else if let Some(rest) = value.strip_prefix('-') {
            ('-', rest)
        } else {
            ('=', value)
        };
        let total_bytes = parse_size_bytes(rest)?;
        match prefix {
            '+' => Ok(Self::Greater(total_bytes)),
            '-' => Ok(Self::Less(total_bytes)),
            _ => Ok(Self::Exact(total_bytes)),
        }
    }

    #[inline]
    pub fn matches(&self, actual_size: u64) -> bool {
        match *self {
            Self::Greater(threshold) => actual_size > threshold,
            Self::Less(threshold) => actual_size < threshold,
            Self::Exact(threshold) => actual_size == threshold,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeFilter {
    Newer(i64),
    Older(i64),
}

fn duration_seconds(unit: &str) -> Result<i64> {
    match unit {
        "M" => Ok(30 * 86400),
        _ => match unit.to_ascii_lowercase().as_str() {
            "" | "s" => Ok(1),
            "m" => Ok(60),
            "h" => Ok(3600),
            "d" => Ok(86400),
            "w" => Ok(7 * 86400),
            "mo" => Ok(30 * 86400),
            "y" => Ok(365 * 86400),
            other => Err(ParseError::new(format!("unknown time unit: '{other}'"))),
        },
    }
}

fn parse_datetime_threshold(value: &str) -> Result<i64> {
    let (date_part, time_part) = match value.split_once(['T', ' ']) {
        Some((date, time)) => (date, Some(time)),
        None => (value, None),
    };

    let mut date_fields = date_part.split('-');
    let year: i32 = date_fields
        .next()
        .and_then(|part| part.parse().ok())
        .ok_or_else(|| ParseError::new(format!("invalid date: '{value}'")))?;
    let month: i32 = date_fields
        .next()
        .and_then(|part| part.parse().ok())
        .ok_or_else(|| ParseError::new(format!("invalid date: '{value}'")))?;
    let day: i32 = date_fields
        .next()
        .and_then(|part| part.parse().ok())
        .ok_or_else(|| ParseError::new(format!("invalid date: '{value}'")))?;
    if date_fields.next().is_some() {
        return Err(ParseError::new(format!("invalid date: '{value}'")));
    }
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return Err(ParseError::new(format!("invalid date: '{value}'")));
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][(month - 1) as usize]
        + i32::from(leap && month == 2);
    if day > days_in_month {
        return Err(ParseError::new(format!("invalid date: '{value}'")));
    }

    let (hour, minute) = match time_part {
        None => (0, 0),
        Some(time) => {
            let mut fields = time.split(':');
            let hour: i32 = fields
                .next()
                .and_then(|part| part.parse().ok())
                .ok_or_else(|| ParseError::new(format!("invalid time of day: '{value}'")))?;
            let minute: i32 = fields
                .next()
                .and_then(|part| part.parse().ok())
                .ok_or_else(|| ParseError::new(format!("invalid time of day: '{value}'")))?;
            if fields.next().is_some() || !(0..=23).contains(&hour) || !(0..=59).contains(&minute) {
                return Err(ParseError::new(format!("invalid time of day: '{value}'")));
            }
            (hour, minute)
        }
    };

    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = year - 1900;
    tm.tm_mon = month - 1;
    tm.tm_mday = day;
    tm.tm_hour = hour;
    tm.tm_min = minute;
    tm.tm_isdst = -1;
    let epoch = unsafe { libc::mktime(&mut tm) };
    if tm.tm_year != year - 1900
        || tm.tm_mon != month - 1
        || tm.tm_mday != day
        || tm.tm_hour != hour
        || tm.tm_min != minute
    {
        return Err(ParseError::new(format!("invalid date: '{value}'")));
    }
    Ok(epoch)
}

pub fn parse_cutoff(value: &str, now_sec: i64) -> Result<i64> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ParseError::new("empty time filter"));
    }
    let digits_end = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    let unit = &value[digits_end..];
    if unit.is_empty() {
        let seconds: i64 = value
            .parse()
            .map_err(|_| ParseError::new(format!("invalid time filter: '{value}'")))?;
        return Ok(now_sec.saturating_sub(seconds));
    }
    if !unit.contains('-') {
        let number: i64 = value[..digits_end]
            .parse()
            .map_err(|_| ParseError::new(format!("invalid time filter: '{value}'")))?;
        let duration = number
            .checked_mul(duration_seconds(unit)?)
            .ok_or_else(|| ParseError::new("time filter overflow"))?;
        return Ok(now_sec.saturating_sub(duration));
    }
    parse_datetime_threshold(value)
}

impl TimeFilter {
    pub fn parse(value: &str, now_sec: i64) -> Result<Self> {
        let value = value.trim();
        if value.is_empty() {
            return Err(ParseError::new("empty time filter"));
        }

        let (prefix, rest) = if let Some(rest) = value.strip_prefix('+') {
            ('+', rest)
        } else if let Some(rest) = value.strip_prefix('-') {
            ('-', rest)
        } else {
            ('-', value)
        };

        let (digits, unit) = rest.split_at(
            rest.find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len()),
        );
        let number: i64 = digits
            .parse()
            .map_err(|_| ParseError::new(format!("invalid number in time filter: '{digits}'")))?;
        let seconds_per_unit = duration_seconds(unit)?;
        let duration = number
            .checked_mul(seconds_per_unit)
            .ok_or_else(|| ParseError::new("time filter overflow"))?;
        let threshold = now_sec.saturating_sub(duration);
        match prefix {
            '+' => Ok(Self::Older(threshold)),
            _ => Ok(Self::Newer(threshold)),
        }
    }

    pub fn parse_cutoff(value: &str, now_sec: i64) -> Result<i64> {
        parse_cutoff(value, now_sec)
    }

    #[inline]
    pub fn matches(&self, actual_mtime_sec: i64) -> bool {
        match *self {
            Self::Newer(threshold) => actual_mtime_sec > threshold,
            Self::Older(threshold) => actual_mtime_sec < threshold,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_size_filter_parse() {
        let filter = SizeFilter::parse("+100M").unwrap();
        assert_eq!(filter, SizeFilter::Greater(104857600));
        assert!(filter.matches(200000000));
        assert!(!filter.matches(50000000));

        let filter_less = SizeFilter::parse("-1K").unwrap();
        assert_eq!(filter_less, SizeFilter::Less(1024));
        assert!(filter_less.matches(500));
        assert!(!filter_less.matches(2000));

        let filter_exact = SizeFilter::parse("42B").unwrap();
        assert_eq!(filter_exact, SizeFilter::Exact(42));
        assert!(filter_exact.matches(42));
    }

    #[test]
    fn test_time_filter_parse() {
        let now = 1_000_000i64;
        let filter = TimeFilter::parse("-1h", now).unwrap();
        assert_eq!(filter, TimeFilter::Newer(now - 3600));
        assert!(filter.matches(now - 1800));
        assert!(!filter.matches(now - 5000));

        let filter_older = TimeFilter::parse("+7d", now).unwrap();
        assert_eq!(filter_older, TimeFilter::Older(now - 7 * 86400));
        assert!(filter_older.matches(now - 10 * 86400));
        assert!(!filter_older.matches(now - 2 * 86400));

        let filter_month = TimeFilter::parse("-1M", now).unwrap();
        assert_eq!(filter_month, TimeFilter::Newer(now - 30 * 86400));
    }

    #[test]
    fn test_time_filter_excludes_exact_cutoff() {
        let threshold = 1_000_000;
        assert!(!TimeFilter::Newer(threshold).matches(threshold));
        assert!(TimeFilter::Newer(threshold).matches(threshold + 1));
        assert!(!TimeFilter::Older(threshold).matches(threshold));
        assert!(TimeFilter::Older(threshold).matches(threshold - 1));
    }

    #[test]
    fn test_size_filter_edge_cases() {
        assert_eq!(SizeFilter::parse("512").unwrap(), SizeFilter::Exact(512));
        assert_eq!(SizeFilter::parse("+2k").unwrap(), SizeFilter::Greater(2048));
        assert_eq!(
            SizeFilter::parse("-4GIB").unwrap(),
            SizeFilter::Less(4 * 1024 * 1024 * 1024)
        );
        assert_eq!(SizeFilter::parse("1c").unwrap(), SizeFilter::Exact(1));
        let zero = SizeFilter::parse("0").unwrap();
        assert!(zero.matches(0));
        assert!(!zero.matches(1));
        assert!(SizeFilter::parse("+0").unwrap().matches(1));

        assert!(SizeFilter::parse("").is_err());
        assert!(SizeFilter::parse("+10Z").is_err());
        assert!(SizeFilter::parse("abc").is_err());
        assert!(SizeFilter::parse("999999999999999999999T").is_err());
    }

    #[test]
    fn test_time_filter_units_and_errors() {
        let now = 1000000i64;
        assert_eq!(
            TimeFilter::parse("5m", now).unwrap(),
            TimeFilter::Newer(now - 300)
        );
        assert_eq!(
            TimeFilter::parse("1w", now).unwrap(),
            TimeFilter::Newer(now - 7 * 86400)
        );
        assert_eq!(
            TimeFilter::parse("1y", now).unwrap(),
            TimeFilter::Newer(now - 365 * 86400)
        );
        assert_eq!(
            TimeFilter::parse("2M", now).unwrap(),
            TimeFilter::Newer(now - 2 * 30 * 86400)
        );
        assert_eq!(
            TimeFilter::parse("2m", now).unwrap(),
            TimeFilter::Newer(now - 120)
        );
        assert_eq!(
            TimeFilter::parse("+24H", now).unwrap(),
            TimeFilter::Older(now - 86400)
        );
        assert_eq!(
            TimeFilter::parse("+3D", now).unwrap(),
            TimeFilter::Older(now - 3 * 86400)
        );

        assert!(TimeFilter::parse("", now).is_err());
        assert!(TimeFilter::parse("-5x", now).is_err());
        assert!(TimeFilter::parse("-h", now).is_err());
        assert!(TimeFilter::parse("99999999999999999999d", now).is_err());
    }

    #[test]
    fn test_parse_cutoff_durations() {
        let now = 1_000_000i64;
        assert_eq!(parse_cutoff("2h", now).unwrap(), now - 7200);
        assert_eq!(parse_cutoff("10m", now).unwrap(), now - 600);
        assert_eq!(parse_cutoff("3d", now).unwrap(), now - 3 * 86400);
        assert_eq!(parse_cutoff("1M", now).unwrap(), now - 30 * 86400);
        assert_eq!(parse_cutoff("90", now).unwrap(), now - 90);
        assert!(parse_cutoff("", now).is_err());
        assert!(parse_cutoff("2q", now).is_err());
        assert!(parse_cutoff("h", now).is_err());
        assert!(parse_cutoff("99999999999999999999d", now).is_err());
    }

    #[test]
    fn test_parse_cutoff_dates() {
        let now = 1_000_000_000i64;

        let expected = {
            let mut tm: libc::tm = unsafe { std::mem::zeroed() };
            tm.tm_year = 2026 - 1900;
            tm.tm_mon = 10;
            tm.tm_mday = 1;
            tm.tm_hour = 15;
            tm.tm_min = 30;
            tm.tm_isdst = -1;
            unsafe { libc::mktime(&mut tm) }
        };
        assert_eq!(parse_cutoff("2026-11-01T15:30", now).unwrap(), expected);
        assert_eq!(parse_cutoff("2026-11-01 15:30", now).unwrap(), expected);
        assert_eq!(
            parse_cutoff("2026-11-01", now).unwrap(),
            parse_cutoff("2026-11-01T00:00", now).unwrap()
        );

        assert!(parse_cutoff("2026-13-01", now).is_err());
        assert!(parse_cutoff("2026-02-30", now).is_err());
        assert!(parse_cutoff("2026-02-29", now).is_err());
        assert!(parse_cutoff("2024-02-29", now).is_ok());
        assert!(parse_cutoff("1960-01-01", now).unwrap() < 0);
        assert!(parse_cutoff("2026-01-01T25:00", now).is_err());
        assert!(parse_cutoff("2026-01-01T00:60", now).is_err());
        assert!(parse_cutoff("2026-01-01T-1:00", now).is_err());
        assert!(parse_cutoff("2026-01-01T00:-1", now).is_err());
        assert!(parse_cutoff("not-a-date", now).is_err());
    }

    proptest! {
        #[test]
        fn prop_size_round_trip(
            amount in 0u64..=(u64::MAX / (1024 * 1024 * 1024)),
            unit in prop::sample::select(vec!["", "B", "K", "KB", "KIB", "M", "MB", "G", "GB", "GiB"]),
        ) {
            let input = format!("{amount}{unit}");
            let expected_multiplier: u64 = match unit.to_ascii_uppercase().as_str() {
                "" | "B" => 1,
                "K" | "KB" | "KIB" => 1024,
                "M" | "MB" => 1024 * 1024,
                "G" | "GB" | "GIB" => 1024 * 1024 * 1024,
                _ => unreachable!(),
            };
            let parsed = parse_size_bytes(&input).unwrap();
            prop_assert_eq!(parsed, amount * expected_multiplier);
        }

        #[test]
        fn prop_size_filter_matches_threshold(
            threshold in 0u64..=u64::MAX - 1,
            actual in 0u64..=u64::MAX,
        ) {
            let greater = SizeFilter::parse(&format!("+{threshold}")).unwrap();
            prop_assert_eq!(greater.matches(actual), actual > threshold);
            let less = SizeFilter::parse(&format!("-{threshold}")).unwrap();
            prop_assert_eq!(less.matches(actual), actual < threshold);
            let exact = SizeFilter::parse(&threshold.to_string()).unwrap();
            prop_assert_eq!(exact.matches(actual), actual == threshold);
        }

        #[test]
        fn prop_parse_filters_never_panics(
            input in ".*",
            now in -1_000_000_000i64..=1_000_000_000i64,
        ) {
            let _ = parse_size_bytes(&input);
            let _ = SizeFilter::parse(&input);
            let _ = parse_cutoff(&input, now);
            let _ = TimeFilter::parse(&input, now);
        }

        #[test]
        fn prop_age_cutoff(
            amount in 0u64..=1_000_000_000,
            unit in prop::sample::select(vec!["s", "m", "h", "d", "w"]),
        ) {
            let now = 2_000_000_000i64;
            let seconds_per_unit: i64 = match unit {
                "s" => 1,
                "m" => 60,
                "h" => 3600,
                "d" => 86400,
                "w" => 7 * 86400,
                _ => unreachable!(),
            };
            let cutoff = parse_cutoff(&format!("{amount}{unit}"), now).unwrap();
            prop_assert_eq!(cutoff, now - amount as i64 * seconds_per_unit);
        }
    }
}
