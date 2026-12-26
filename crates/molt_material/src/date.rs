//! Calendar dates and times of day, and the English texts the pickers show.
//!
//! molt has no date library: [`Date`] is a day of the proleptic Gregorian
//! calendar (the calendar of Dart's `DateTime`, extended before 1582) and
//! [`TimeOfDay`] an hour and a minute, both without a time zone.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// A day of the week.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[allow(missing_docs)]
pub enum Weekday {
    Sunday,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
}

impl Weekday {
    /// The days, Sunday first.
    pub const ALL: [Self; 7] = [
        Self::Sunday,
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
    ];

    /// 0 for Sunday up to 6 for Saturday, as Flutter's
    /// `firstDayOfWeekIndex` counts.
    pub fn index(self) -> usize {
        match self {
            Self::Sunday => 0,
            Self::Monday => 1,
            Self::Tuesday => 2,
            Self::Wednesday => 3,
            Self::Thursday => 4,
            Self::Friday => 5,
            Self::Saturday => 6,
        }
    }

    /// The English name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Sunday => "Sunday",
            Self::Monday => "Monday",
            Self::Tuesday => "Tuesday",
            Self::Wednesday => "Wednesday",
            Self::Thursday => "Thursday",
            Self::Friday => "Friday",
            Self::Saturday => "Saturday",
        }
    }

    /// The first three letters of the name.
    pub fn short_name(self) -> &'static str {
        &self.name()[..3]
    }

    /// The first letter of the name.
    pub fn narrow_name(self) -> &'static str {
        &self.name()[..1]
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Whether `year` has a February 29.
pub fn is_leap_year(year: i32) -> bool {
    year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0)
}

/// How many days `month` (1 to 12) of `year` has; 0 for another month.
/// Flutter's `DateUtils.getDaysInMonth`.
pub fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// A day of the proleptic Gregorian calendar. Year 0 is the year before
/// year 1. Ordered by time.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

impl fmt::Debug for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl fmt::Display for Date {
    /// ISO 8601: `2026-08-17`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl Date {
    /// The day, or `None` when there is no such day.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        (day >= 1 && day <= days_in_month(year, month)).then_some(Self { year, month, day })
    }

    /// The day with `month` and `day` moved into range: `clamped(2025, 2,
    /// 31)` is February 28.
    pub fn clamped(year: i32, month: u8, day: u8) -> Self {
        let month = month.clamp(1, 12);
        Self {
            year,
            month,
            day: day.clamp(1, days_in_month(year, month)),
        }
    }

    /// The first day of a month; `month` is moved into 1 to 12.
    pub fn first_of_month(year: i32, month: u8) -> Self {
        Self::clamped(year, month, 1)
    }

    /// Today in UTC. The standard library has no time zones, so close to
    /// midnight this differs from the user's date; an app that knows the
    /// time zone passes its own date to the pickers.
    pub fn today_utc() -> Self {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Self::from_days_since_epoch(i64::try_from(seconds / 86_400).unwrap_or(0))
    }

    /// The year.
    pub fn year(self) -> i32 {
        self.year
    }

    /// The month, 1 to 12.
    pub fn month(self) -> u8 {
        self.month
    }

    /// The day of the month, from 1.
    pub fn day(self) -> u8 {
        self.day
    }

    /// Days since January 1, 1970; negative before.
    pub fn days_since_epoch(self) -> i64 {
        // Years start on March 1 here, so the leap day comes last; 400
        // years are always 146097 days.
        let month = i64::from(self.month);
        let year = i64::from(self.year) - i64::from(month <= 2);
        let era = year.div_euclid(400);
        let year_of_era = year.rem_euclid(400);
        let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    /// The day `days` after January 1, 1970. Years beyond `i32` saturate.
    pub fn from_days_since_epoch(days: i64) -> Self {
        let shifted = days.saturating_add(719_468);
        let era = shifted.div_euclid(146_097);
        let day_of_era = shifted.rem_euclid(146_097);
        let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted_month = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
        let month = (shifted_month + 2) % 12 + 1;
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        let fallback = if year < 0 { i32::MIN } else { i32::MAX };
        Self::clamped(
            i32::try_from(year).unwrap_or(fallback),
            u8::try_from(month).unwrap_or(1),
            u8::try_from(day).unwrap_or(1),
        )
    }

    /// The day of the week.
    pub fn weekday(self) -> Weekday {
        // January 1, 1970 was a Thursday.
        let index = (self.days_since_epoch() + 4).rem_euclid(7);
        Weekday::ALL[usize::try_from(index).unwrap_or(0)]
    }

    /// The day `days` later, or earlier when negative.
    #[must_use]
    pub fn add_days(self, days: i64) -> Self {
        Self::from_days_since_epoch(self.days_since_epoch().saturating_add(days))
    }

    /// The same day `months` later, or earlier when negative; the last day
    /// of the month when that month is shorter.
    #[must_use]
    pub fn add_months(self, months: i32) -> Self {
        let total = i64::from(self.year) * 12 + i64::from(self.month) - 1 + i64::from(months);
        let year = total.div_euclid(12);
        let fallback = if year < 0 { i32::MIN } else { i32::MAX };
        Self::clamped(
            i32::try_from(year).unwrap_or(fallback),
            u8::try_from(total.rem_euclid(12) + 1).unwrap_or(1),
            self.day,
        )
    }

    /// Whole months from the month of `self` to the month of `other`,
    /// whatever the days. Flutter's `DateUtils.monthDelta`.
    pub fn months_until(self, other: Self) -> i32 {
        (other.year - self.year) * 12 + i32::from(other.month) - i32::from(self.month)
    }

    /// Whether both days are in the same month of the same year.
    pub fn is_same_month(self, other: Self) -> bool {
        (self.year, self.month) == (other.year, other.month)
    }

    /// The day kept inside `first..=last`.
    #[must_use]
    pub fn clamp_to(self, first: Self, last: Self) -> Self {
        self.min(last).max(first)
    }

    /// How many days of the first week of the month come before its first
    /// day, for weeks starting on `first_day_of_week`. Flutter's
    /// `DateUtils.firstDayOffset`.
    pub fn first_day_offset(self, first_day_of_week: Weekday) -> usize {
        let first = Self { day: 1, ..self }.weekday().index();
        (first + 7 - first_day_of_week.index()) % 7
    }

    /// The English name of the month.
    pub fn month_name(self) -> &'static str {
        MONTHS[usize::from(self.month) - 1]
    }

    fn short_month_name(self) -> &'static str {
        &self.month_name()[..3]
    }

    /// `August 2026`. Flutter's `formatMonthYear`.
    pub fn format_month_year(self) -> String {
        format!("{} {}", self.month_name(), self.year)
    }

    /// `Mon, Aug 17`. Flutter's `formatMediumDate`.
    pub fn format_medium(self) -> String {
        format!(
            "{}, {} {}",
            self.weekday().short_name(),
            self.short_month_name(),
            self.day
        )
    }

    /// `Aug 17`. Flutter's `formatShortMonthDay`.
    pub fn format_short_month_day(self) -> String {
        format!("{} {}", self.short_month_name(), self.day)
    }

    /// `Aug 17, 2026`. Flutter's `formatShortDate`.
    pub fn format_short(self) -> String {
        format!("{} {}, {}", self.short_month_name(), self.day, self.year)
    }

    /// `Monday, August 17, 2026`. Flutter's `formatFullDate`.
    pub fn format_full(self) -> String {
        format!(
            "{}, {} {}, {}",
            self.weekday().name(),
            self.month_name(),
            self.day,
            self.year
        )
    }

    /// `08/17/2026`. Flutter's `formatCompactDate`.
    pub fn format_compact(self) -> String {
        format!("{:02}/{:02}/{:04}", self.month, self.day, self.year)
    }

    /// Reads `8/17/2026`, month first. Flutter's `parseCompactDate`: the
    /// year is at least 1 and the day must exist.
    pub fn parse_compact(text: &str) -> Option<Self> {
        let mut parts = text.trim().split('/');
        let (month, day, year) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if ![month, day, year].into_iter().all(digits) {
            return None;
        }
        let year = year.parse::<i32>().ok().filter(|y| *y >= 1)?;
        Self::new(year, month.parse().ok()?, day.parse().ok()?)
    }
}

/// The half of a 12 hour clock day. Flutter's `DayPeriod`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DayPeriod {
    /// Before noon.
    Am,
    /// From noon on.
    Pm,
}

/// An hour and a minute of a day. Flutter's `TimeOfDay`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TimeOfDay {
    hour: u8,
    minute: u8,
}

impl TimeOfDay {
    /// The time; `hour` is taken modulo 24 and `minute` modulo 60.
    pub fn new(hour: u8, minute: u8) -> Self {
        Self {
            hour: hour % 24,
            minute: minute % 60,
        }
    }

    /// The hour, 0 to 23.
    pub fn hour(self) -> u8 {
        self.hour
    }

    /// The minute, 0 to 59.
    pub fn minute(self) -> u8 {
        self.minute
    }

    /// Before or after noon.
    pub fn period(self) -> DayPeriod {
        if self.hour < 12 {
            DayPeriod::Am
        } else {
            DayPeriod::Pm
        }
    }

    /// The hour a 12 hour clock shows: 12, then 1 to 11.
    pub fn hour_of_period(self) -> u8 {
        match self.hour % 12 {
            0 => 12,
            hour => hour,
        }
    }

    /// The same clock face time in `period`.
    #[must_use]
    pub fn with_period(self, period: DayPeriod) -> Self {
        let base = if period == DayPeriod::Pm { 12 } else { 0 };
        Self::new(self.hour % 12 + base, self.minute)
    }

    /// The time with another hour, 0 to 23.
    #[must_use]
    pub fn with_hour(self, hour: u8) -> Self {
        Self::new(hour, self.minute)
    }

    /// The time with another minute.
    #[must_use]
    pub fn with_minute(self, minute: u8) -> Self {
        Self::new(self.hour, minute)
    }

    /// `7:05 PM`, or `19:05` on a 24 hour clock.
    pub fn format(self, always_use_24_hour_format: bool) -> String {
        if always_use_24_hour_format {
            format!("{:02}:{:02}", self.hour, self.minute)
        } else {
            let period = match self.period() {
                DayPeriod::Am => "AM",
                DayPeriod::Pm => "PM",
            };
            format!("{}:{:02} {period}", self.hour_of_period(), self.minute)
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn d(year: i32, month: u8, day: u8) -> Date {
        Date::new(year, month, day).unwrap()
    }

    #[test]
    fn leap_years() {
        for (year, leap) in [
            (2024, true),
            (2023, false),
            (2000, true),
            (1900, false),
            (2100, false),
            (0, true),
            (-4, true),
            (-100, false),
            (-400, true),
        ] {
            assert_eq!(is_leap_year(year), leap, "{year}");
            assert_eq!(days_in_month(year, 2), if leap { 29 } else { 28 });
        }
    }

    #[test]
    fn month_lengths_add_up() {
        let sum = |y| (1..=12).map(|m| u32::from(days_in_month(y, m))).sum::<u32>();
        assert_eq!(sum(2023), 365);
        assert_eq!(sum(2024), 366);
        assert_eq!(days_in_month(2024, 0), 0);
        assert_eq!(days_in_month(2024, 13), 0);
    }

    #[test]
    fn only_real_days_exist() {
        assert!(Date::new(2024, 2, 29).is_some());
        for (y, m, day) in [
            (2023, 2, 29),
            (2024, 4, 31),
            (2024, 1, 0),
            (2024, 0, 1),
            (2024, 13, 1),
        ] {
            assert_eq!(Date::new(y, m, day), None);
        }
        assert_eq!(Date::clamped(2023, 2, 31), d(2023, 2, 28));
        assert_eq!(Date::clamped(2023, 14, 0), d(2023, 12, 1));
    }

    #[test]
    fn epoch_days() {
        for (date, days) in [
            (d(1970, 1, 1), 0),
            (d(1969, 12, 31), -1),
            (d(1970, 3, 1), 59),
            (d(2000, 1, 1), 10_957),
            (d(2000, 2, 29), 11_016),
            (d(2000, 3, 1), 11_017),
            (d(1, 1, 1), -719_162),
            (d(0, 3, 1), -719_468),
        ] {
            assert_eq!(date.days_since_epoch(), days, "{date}");
            assert_eq!(Date::from_days_since_epoch(days), date);
        }
    }

    /// Walks two whole 400 year cycles, one across year 0, comparing the
    /// arithmetic with a plain count of days.
    #[test]
    fn every_day_of_two_cycles_round_trips() {
        for start in [-399, 1800] {
            let mut expected = d(start, 1, 1);
            let mut days = expected.days_since_epoch();
            let mut weekday = expected.weekday().index();
            while expected.year() < start + 401 {
                let date = Date::from_days_since_epoch(days);
                assert_eq!(date, expected);
                assert_eq!(date.days_since_epoch(), days);
                assert_eq!(date.weekday().index(), weekday);
                let (y, m, day) = (expected.year(), expected.month(), expected.day());
                expected = Date::new(y, m, day + 1)
                    .or_else(|| Date::new(y, m + 1, 1))
                    .unwrap_or_else(|| d(y + 1, 1, 1));
                days += 1;
                weekday = (weekday + 1) % 7;
            }
        }
    }

    #[test]
    fn known_weekdays() {
        assert_eq!(d(1970, 1, 1).weekday(), Weekday::Thursday);
        assert_eq!(d(2000, 1, 1).weekday(), Weekday::Saturday);
        assert_eq!(d(2024, 2, 29).weekday(), Weekday::Thursday);
        assert_eq!(d(1969, 7, 20).weekday(), Weekday::Sunday);
        assert_eq!(d(1582, 10, 15).weekday(), Weekday::Friday);
    }

    #[test]
    fn adding_days_crosses_months_and_years() {
        assert_eq!(d(2024, 2, 28).add_days(1), d(2024, 2, 29));
        assert_eq!(d(2024, 2, 28).add_days(2), d(2024, 3, 1));
        assert_eq!(d(2023, 12, 31).add_days(1), d(2024, 1, 1));
        assert_eq!(d(2024, 1, 1).add_days(-1), d(2023, 12, 31));
        assert_eq!(d(2024, 1, 1).add_days(366), d(2025, 1, 1));
    }

    #[test]
    fn adding_months_keeps_the_day_when_it_exists() {
        assert_eq!(d(2024, 1, 31).add_months(1), d(2024, 2, 29));
        assert_eq!(d(2023, 1, 31).add_months(1), d(2023, 2, 28));
        assert_eq!(d(2024, 1, 15).add_months(-1), d(2023, 12, 15));
        assert_eq!(d(2024, 11, 30).add_months(14), d(2026, 1, 30));
        assert_eq!(d(1, 1, 1).add_months(-13), d(-1, 12, 1));
    }

    #[test]
    fn months_between() {
        assert_eq!(d(2024, 1, 31).months_until(d(2024, 2, 1)), 1);
        assert_eq!(d(2024, 1, 1).months_until(d(2023, 11, 30)), -2);
        for n in -30..30 {
            let base = d(2024, 5, 9);
            assert_eq!(base.months_until(base.add_months(n)), n);
        }
    }

    #[test]
    fn order_and_clamp() {
        assert!(d(2023, 12, 31) < d(2024, 1, 1));
        assert!(d(2024, 1, 31) < d(2024, 2, 1));
        let (a, b) = (d(2024, 1, 10), d(2024, 1, 20));
        assert_eq!(d(2024, 1, 1).clamp_to(a, b), a);
        assert_eq!(d(2024, 2, 1).clamp_to(a, b), b);
        assert_eq!(d(2024, 1, 15).clamp_to(a, b), d(2024, 1, 15));
    }

    #[test]
    fn offset_of_the_first_day() {
        // August 2026 starts on a Saturday.
        let date = d(2026, 8, 17);
        assert_eq!(date.first_day_offset(Weekday::Sunday), 6);
        assert_eq!(date.first_day_offset(Weekday::Monday), 5);
        assert_eq!(date.first_day_offset(Weekday::Saturday), 0);
    }

    #[test]
    fn texts() {
        let date = d(2026, 8, 7);
        assert_eq!(date.to_string(), "2026-08-07");
        assert_eq!(date.format_month_year(), "August 2026");
        assert_eq!(date.format_medium(), "Fri, Aug 7");
        assert_eq!(date.format_short_month_day(), "Aug 7");
        assert_eq!(date.format_short(), "Aug 7, 2026");
        assert_eq!(date.format_full(), "Friday, August 7, 2026");
        assert_eq!(date.format_compact(), "08/07/2026");
    }

    #[test]
    fn parsing() {
        assert_eq!(Date::parse_compact("08/07/2026"), Some(d(2026, 8, 7)));
        assert_eq!(Date::parse_compact(" 8/7/2026 "), Some(d(2026, 8, 7)));
        for bad in [
            "",
            "8/7",
            "8/7/2026/1",
            "2/30/2024",
            "13/1/2024",
            "a/b/c",
            "+8/7/2026",
            "8/7/0",
            "//",
            "8-7-2026",
            "999/1/2024",
        ] {
            assert_eq!(Date::parse_compact(bad), None, "{bad}");
        }
    }

    #[test]
    fn times() {
        let t = TimeOfDay::new(0, 5);
        assert_eq!((t.hour_of_period(), t.period()), (12, DayPeriod::Am));
        assert_eq!(t.format(false), "12:05 AM");
        assert_eq!(t.format(true), "00:05");
        let t = t.with_period(DayPeriod::Pm);
        assert_eq!(t, TimeOfDay::new(12, 5));
        assert_eq!(t.format(false), "12:05 PM");
        assert_eq!(TimeOfDay::new(19, 30).format(false), "7:30 PM");
        assert_eq!(TimeOfDay::new(19, 30).with_period(DayPeriod::Am).hour(), 7);
        assert_eq!(TimeOfDay::new(25, 61), TimeOfDay::new(1, 1));
        assert_eq!(
            TimeOfDay::new(1, 1).with_hour(9).with_minute(8),
            TimeOfDay::new(9, 8)
        );
    }
}
