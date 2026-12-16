//! Two real time zones, rules included, for the date tests (§ 16): Paris and
//! Montreal with their daylight saving changes. Written here because the
//! IANA database crate (`chrono-tz`) is unmaintained and fails `cargo audit`.

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveDateTime, Utc, Weekday};
use pinkha::infrastructure::vault::dates::WallClockZone;

/// A zone with one standard offset and a summer offset between two instants
/// of each year.
pub struct RuleZone {
    standard: i32,
    summer: i32,
    /// The UTC instants summer time starts and ends, for a year.
    rule: fn(i32) -> (NaiveDateTime, NaiveDateTime),
}

/// Europe/Paris: UTC+1, UTC+2 from the last Sunday of March to the last
/// Sunday of October, both at 01:00 UTC.
pub const PARIS: RuleZone = RuleZone {
    standard: 3600,
    summer: 7200,
    rule: |year| (last_sunday(year, 3, 1), last_sunday(year, 10, 1)),
};

/// America/Montreal: UTC−5, UTC−4 from the second Sunday of March (07:00
/// UTC) to the first Sunday of November (06:00 UTC).
pub const MONTREAL: RuleZone = RuleZone {
    standard: -5 * 3600,
    summer: -4 * 3600,
    rule: |year| (nth_sunday(year, 3, 2, 7), nth_sunday(year, 11, 1, 6)),
};

fn sunday_on_or_after(day: NaiveDate) -> NaiveDate {
    let mut day = day;
    while day.weekday() != Weekday::Sun {
        day += Duration::days(1);
    }
    day
}

fn at(day: NaiveDate, hour: u32) -> NaiveDateTime {
    day.and_hms_opt(hour, 0, 0).unwrap_or_default()
}

fn last_sunday(year: i32, month: u32, hour: u32) -> NaiveDateTime {
    let next_month = NaiveDate::from_ymd_opt(year, month + 1, 1).unwrap_or_default();
    let mut day = next_month - Duration::days(1);
    while day.weekday() != Weekday::Sun {
        day -= Duration::days(1);
    }
    at(day, hour)
}

fn nth_sunday(year: i32, month: u32, n: i64, hour: u32) -> NaiveDateTime {
    let first = sunday_on_or_after(NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_default());
    at(first + Duration::weeks(n - 1), hour)
}

fn offset(seconds: i32) -> FixedOffset {
    FixedOffset::east_opt(seconds)
        .unwrap_or(FixedOffset::east_opt(0).unwrap_or_else(|| unreachable!()))
}

impl WallClockZone for RuleZone {
    fn offset_at(&self, wall: NaiveDateTime) -> FixedOffset {
        let fits = |seconds: i32| {
            let instant = (wall - Duration::seconds(i64::from(seconds))).and_utc();
            self.offset_at_instant(instant).local_minus_utc() == seconds
        };
        // An overlap takes the earlier instant (summer time); a gap the
        // offset before it (standard time).
        if fits(self.summer) {
            offset(self.summer)
        } else {
            offset(self.standard)
        }
    }

    fn offset_at_instant(&self, instant: DateTime<Utc>) -> FixedOffset {
        let (start, end) = (self.rule)(instant.year());
        let naive = instant.naive_utc();
        if (start..end).contains(&naive) {
            offset(self.summer)
        } else {
            offset(self.standard)
        }
    }
}

#[test]
fn the_rules_change_on_the_right_days() {
    let instant = |s: &str| {
        DateTime::parse_from_rfc3339(s)
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_default()
    };
    let hours =
        |zone: &RuleZone, s: &str| zone.offset_at_instant(instant(s)).local_minus_utc() / 3600;
    assert_eq!(hours(&PARIS, "2026-03-29T00:59:59Z"), 1);
    assert_eq!(hours(&PARIS, "2026-03-29T01:00:00Z"), 2);
    assert_eq!(hours(&PARIS, "2026-10-25T00:59:59Z"), 2);
    assert_eq!(hours(&PARIS, "2026-10-25T01:00:00Z"), 1);
    assert_eq!(hours(&MONTREAL, "2026-03-08T06:59:59Z"), -5);
    assert_eq!(hours(&MONTREAL, "2026-03-08T07:00:00Z"), -4);
    assert_eq!(hours(&MONTREAL, "2026-11-01T05:59:59Z"), -4);
    assert_eq!(hours(&MONTREAL, "2026-11-01T06:00:00Z"), -5);
    let wall = |s: &str| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").unwrap_or_default();
    // 02:30 does not exist on 29 March in Paris, and exists twice on 25 October.
    assert_eq!(
        PARIS.offset_at(wall("2026-03-29T02:30")).local_minus_utc(),
        3600
    );
    assert_eq!(
        PARIS.offset_at(wall("2026-10-25T02:30")).local_minus_utc(),
        7200
    );
    assert_eq!(
        PARIS.offset_at(wall("2026-07-01T12:00")).local_minus_utc(),
        7200
    );
}
