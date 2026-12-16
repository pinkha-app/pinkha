//! Every date-time rule of the vault format, in one file
//! (`VAULT-FORMAT.md` § 16). chrono is used here and nowhere else in the
//! vault code, so the planned move to jiff (#416) changes this file only.
//!
//! The scheme: an instant is written twice.
//!
//! ```yaml
//! created: 2026-12-16T09:30                       # wall clock, for Obsidian
//! pinkha_created: 2026-12-16T09:30:00.123+01:00   # the instant, with the offset used when written
//! ```
//!
//! Obsidian recognises a date-time only as `YYYY-MM-DDTHH:mm`, with no zone;
//! a wall clock alone would name another instant once read in another zone.
//! `pinkha_created` keeps the instant **and the offset it was written in**,
//! and every comparison happens in that stored offset — never in the zone of
//! the machine reading, so neither travel nor a DST change looks like an edit.

use chrono::{
    DateTime, FixedOffset, LocalResult, NaiveDate, NaiveDateTime, Offset, SecondsFormat, TimeZone,
    Utc,
};

/// The time zone a write or a read happens in, given explicitly: the codec
/// never reads the machine's zone. Any chrono [`TimeZone`] is one
/// (`chrono_tz::Europe::Paris`, `FixedOffset`, `Local`); the app passes the
/// zone of the device.
pub trait ZoneOffsets {
    /// The offset in force at an instant.
    fn offset_at(&self, instant: &DateTime<Utc>) -> FixedOffset;
    /// The offset a wall clock reading belongs to. In a DST overlap the
    /// earlier one; in a DST gap the offset just before the gap.
    fn offset_for_wall_clock(&self, wall: &NaiveDateTime) -> FixedOffset;
}

impl<Tz: TimeZone> ZoneOffsets for Tz {
    fn offset_at(&self, instant: &DateTime<Utc>) -> FixedOffset {
        self.offset_from_utc_datetime(&instant.naive_utc()).fix()
    }

    fn offset_for_wall_clock(&self, wall: &NaiveDateTime) -> FixedOffset {
        match self.offset_from_local_datetime(wall) {
            LocalResult::Single(offset) => offset.fix(),
            LocalResult::Ambiguous(earlier, _) => earlier.fix(),
            LocalResult::None => self.offset_from_utc_datetime(wall).fix(),
        }
    }
}

/// An instant with the offset it is shown in.
pub type Instant = DateTime<FixedOffset>;

const WALL_CLOCK: &str = "%Y-%m-%dT%H:%M";

/// An RFC 3339 date-time (`…T09:30:00+01:00`, `…Z`, with or without
/// fractions of a second).
pub fn parse_instant(text: &str) -> Option<Instant> {
    DateTime::parse_from_rfc3339(text.trim()).ok()
}

/// The exact form written to `pinkha_*` keys: RFC 3339 with its own offset
/// (never `Z`), fractions of a second only when there are some.
pub fn format_instant(instant: &Instant) -> String {
    instant.to_rfc3339_opts(SecondsFormat::AutoSi, false)
}

/// The wall clock Obsidian reads, in the instant's own offset, to the minute.
pub fn wall_clock(instant: &Instant) -> String {
    instant.naive_local().format(WALL_CLOCK).to_string()
}

/// A wall clock as Obsidian writes it — `YYYY-MM-DDTHH:mm`, with seconds or a
/// space accepted, or a date alone (midnight).
pub fn parse_wall_clock(text: &str) -> Option<NaiveDateTime> {
    let text = text.trim();
    for format in [
        WALL_CLOCK,
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%d %H:%M:%S",
    ] {
        if let Ok(wall) = NaiveDateTime::parse_from_str(text, format) {
            return Some(wall);
        }
    }
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .and_then(|day| day.and_hms_opt(0, 0, 0))
}

fn to_the_minute(wall: &NaiveDateTime) -> String {
    wall.format(WALL_CLOCK).to_string()
}

/// N11: two date-times are the same when they name the same instant to the
/// second (`+00:00` ≡ `Z`, fractions ignored). Text that is not a date-time
/// compares as text.
pub fn same_instant(a: &str, b: &str) -> bool {
    match (parse_instant(a), parse_instant(b)) {
        (Some(a), Some(b)) => a.timestamp() == b.timestamp(),
        _ => a == b,
    }
}

/// A date read from a `created` / `pinkha_created` pair (or `published` /
/// `pinkha_published`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadDate {
    /// The instant, RFC 3339, in the stored offset.
    pub value: String,
    /// True when the wall clock was changed outside Pinkha (in Obsidian):
    /// the change won, and both keys must be written again.
    pub edited_outside: bool,
}

/// Reads a date pair (§ 16). `zone` is used only for a wall clock that has
/// no stored instant beside it (a note written by Obsidian).
pub fn read_date_pair(
    wall: Option<&str>,
    exact: Option<&str>,
    zone: &dyn ZoneOffsets,
) -> Option<ReadDate> {
    if let Some(stored) = exact.and_then(parse_instant) {
        let unchanged = ReadDate {
            value: exact.unwrap_or_default().trim().to_string(),
            edited_outside: false,
        };
        let Some(typed) = wall.and_then(parse_wall_clock) else {
            return Some(unchanged);
        };
        if to_the_minute(&typed) == wall_clock(&stored) {
            return Some(unchanged);
        }
        // Read in the STORED offset, never the current zone: only then is the
        // result the same wherever the file is opened.
        let offset = *stored.offset();
        let edited = offset.from_local_datetime(&typed).single()?;
        return Some(ReadDate {
            value: format_instant(&edited),
            edited_outside: true,
        });
    }
    let wall = wall?;
    if parse_instant(wall).is_some() {
        // A full RFC 3339 instant in `created` (files written before § 16).
        return Some(ReadDate {
            value: wall.trim().to_string(),
            edited_outside: false,
        });
    }
    let typed = parse_wall_clock(wall)?;
    let offset = zone.offset_for_wall_clock(&typed);
    let instant = offset.from_local_datetime(&typed).single()?;
    Some(ReadDate {
        value: format_instant(&instant),
        edited_outside: false,
    })
}

/// The two keys to write for an instant: `(wall clock, exact)`. An instant
/// that carries no chosen offset yet — one in UTC, as the app's clocks give
/// it — is first moved to the offset of `localize_in` at that instant; an
/// instant that already has an offset keeps it. `None` when `value` is not a
/// date-time.
pub fn write_date_pair(
    value: &str,
    localize_in: Option<&dyn ZoneOffsets>,
) -> Option<(String, String)> {
    let mut instant = parse_instant(value)?;
    if let Some(zone) = localize_in
        && instant.offset().local_minus_utc() == 0
    {
        let offset = zone.offset_at(&instant.with_timezone(&Utc));
        instant = instant.with_timezone(&offset);
    }
    Some((wall_clock(&instant), format_instant(&instant)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono_tz::America::Montreal;
    use chrono_tz::Europe::Paris;

    #[test]
    fn a_utc_instant_is_written_in_the_offset_of_the_writing_zone() {
        let (wall, exact) =
            write_date_pair("2026-12-16T08:30:00.123+00:00", Some(&Paris)).expect("date");
        assert_eq!(wall, "2026-12-16T09:30");
        assert_eq!(exact, "2026-12-16T09:30:00.123+01:00");
        let (wall, exact) = write_date_pair("2026-07-01T08:30:00Z", Some(&Paris)).expect("date");
        assert_eq!(wall, "2026-07-01T10:30");
        assert_eq!(exact, "2026-07-01T10:30:00+02:00");
    }

    #[test]
    fn an_instant_with_an_offset_keeps_it_wherever_it_is_written() {
        let (wall, exact) =
            write_date_pair("2026-12-16T09:30:00+01:00", Some(&Montreal)).expect("date");
        assert_eq!(wall, "2026-12-16T09:30");
        assert_eq!(exact, "2026-12-16T09:30:00+01:00");
        assert!(write_date_pair("not a date", None).is_none());
    }

    #[test]
    fn travel_is_not_an_edit() {
        let read = read_date_pair(
            Some("2026-12-16T09:30"),
            Some("2026-12-16T09:30:00+01:00"),
            &Montreal,
        )
        .expect("date");
        assert_eq!(read.value, "2026-12-16T09:30:00+01:00");
        assert!(!read.edited_outside);
    }

    #[test]
    fn a_wall_clock_changed_in_obsidian_wins_in_the_stored_offset() {
        let read = read_date_pair(
            Some("2026-12-16T11:00"),
            Some("2026-12-16T09:30:00.5+01:00"),
            &Montreal,
        )
        .expect("date");
        assert_eq!(read.value, "2026-12-16T11:00:00+01:00");
        assert!(read.edited_outside);
    }

    #[test]
    fn a_wall_clock_alone_takes_the_offset_of_the_reading_zone() {
        let read = read_date_pair(Some("2026-07-01T10:30"), None, &Paris).expect("date");
        assert_eq!(read.value, "2026-07-01T10:30:00+02:00");
        let read = read_date_pair(Some("2026-12-01"), None, &Paris).expect("date");
        assert_eq!(read.value, "2026-12-01T00:00:00+01:00");
        let legacy = read_date_pair(Some("2026-12-16T09:30:00Z"), None, &Paris).expect("date");
        assert_eq!(legacy.value, "2026-12-16T09:30:00Z");
        assert!(read_date_pair(Some("soon"), None, &Paris).is_none());
        assert!(read_date_pair(None, None, &Paris).is_none());
        let only_exact =
            read_date_pair(None, Some("2026-12-16T09:30:00+01:00"), &Paris).expect("date");
        assert_eq!(only_exact.value, "2026-12-16T09:30:00+01:00");
        let garbage_wall =
            read_date_pair(Some("??"), Some("2026-12-16T09:30:00+01:00"), &Paris).expect("date");
        assert!(!garbage_wall.edited_outside);
    }

    #[test]
    fn dst_gap_and_overlap_resolve_deterministically() {
        // 2026-03-29 02:30 does not exist in Paris; 2026-10-25 02:30 exists twice.
        let gap = parse_wall_clock("2026-03-29T02:30").expect("wall");
        assert_eq!(Paris.offset_for_wall_clock(&gap).local_minus_utc(), 3600);
        let overlap = parse_wall_clock("2026-10-25T02:30").expect("wall");
        assert_eq!(
            Paris.offset_for_wall_clock(&overlap).local_minus_utc(),
            7200
        );
        assert!(parse_wall_clock("2026-10-25 02:30:10").is_some());
    }

    #[test]
    fn instants_compare_to_the_second() {
        assert!(same_instant(
            "2026-12-16T08:30:00.999999+00:00",
            "2026-12-16T09:30:00+01:00"
        ));
        assert!(same_instant(
            "2026-12-16T08:30:00Z",
            "2026-12-16T08:30:00+00:00"
        ));
        assert!(!same_instant(
            "2026-12-16T08:30:01Z",
            "2026-12-16T08:30:00Z"
        ));
        assert!(same_instant("x", "x"));
        assert!(!same_instant("x", "y"));
    }
}
