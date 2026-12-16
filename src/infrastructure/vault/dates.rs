//! Dates with a time: a wall-clock time for Obsidian, an instant for Pinkha
//! (VAULT-FORMAT § 16).
//!
//! Obsidian only recognises a date-time written `YYYY-MM-DDTHH:mm` — no
//! seconds, no offset. That is a wall-clock time, not an instant. So a value
//! with a time is written twice:
//!
//! ```yaml
//! created: 2026-12-16T09:30                       # wall clock, for Obsidian
//! pinkha_created: 2026-12-16T09:30:00.123+01:00   # the instant, with the offset it was written in
//! ```
//!
//! The wall clock is always derived from the instant **in the instant's own
//! offset**, never in the reader's time zone, so travelling or a daylight
//! saving change never looks like an edit. When the two disagree, someone
//! edited the wall clock in Obsidian: the edit wins, read in the stored
//! offset.
//!
//! Shared by the book codec (a Date column with a time) and the leaf codec
//! (`created` / `published`). chrono is used here and nowhere else in the
//! vault code, so the planned move to jiff (#416) changes this file only.

use chrono::{
    DateTime, FixedOffset, Local, LocalResult, NaiveDate, NaiveDateTime, Offset, SecondsFormat,
    TimeZone, Timelike, Utc,
};

/// The time zone a read or a write happens in, given explicitly: the codecs
/// never read the machine's zone themselves. Any chrono [`TimeZone`] is one
/// (`FixedOffset`, `Local`); [`LocalZone`] is the device's.
pub trait WallClockZone {
    /// The UTC offset in force at a wall-clock time: for a wall clock that
    /// has no stored instant yet. In a DST overlap the earlier offset; in a
    /// gap, the offset before it.
    fn offset_at(&self, wall: NaiveDateTime) -> FixedOffset;

    /// The UTC offset in force at an instant: the offset a new instant is
    /// written in.
    fn offset_at_instant(&self, instant: DateTime<Utc>) -> FixedOffset;
}

impl<Tz: TimeZone> WallClockZone for Tz {
    fn offset_at(&self, wall: NaiveDateTime) -> FixedOffset {
        match self.offset_from_local_datetime(&wall) {
            LocalResult::Single(offset) => offset.fix(),
            LocalResult::Ambiguous(earlier, _) => earlier.fix(),
            // In a gap, the offset in force a few hours before it.
            LocalResult::None => self
                .offset_from_utc_datetime(&(wall - chrono::Duration::hours(3)))
                .fix(),
        }
    }

    fn offset_at_instant(&self, instant: DateTime<Utc>) -> FixedOffset {
        self.offset_from_utc_datetime(&instant.naive_utc()).fix()
    }
}

/// The device's current time zone.
pub struct LocalZone;

impl WallClockZone for LocalZone {
    fn offset_at(&self, wall: NaiveDateTime) -> FixedOffset {
        Local
            .offset_from_local_datetime(&wall)
            .earliest()
            .map(|o| o.fix())
            .unwrap_or_else(|| Local::now().offset().fix())
    }

    fn offset_at_instant(&self, instant: DateTime<Utc>) -> FixedOffset {
        Local.offset_from_utc_datetime(&instant.naive_utc()).fix()
    }
}

const WALL_FORMAT: &str = "%Y-%m-%dT%H:%M";

/// A value split into what the file stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DateParts {
    /// `YYYY-MM-DD`: a date alone, written once.
    Date(String),
    /// A date with a time: the wall clock, then the instant.
    WallAndInstant { wall: String, instant: String },
    /// Anything else, kept as text.
    Other(String),
}

/// How a stored value reads back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadDate {
    /// The value for the model: a date, an RFC 3339 instant, or the text.
    pub value: String,
    /// The file should be rewritten (wall clock edited in Obsidian, instant
    /// missing or stale, or an instant written in the wall-clock key).
    pub needs_rewrite: bool,
}

/// True for `YYYY-MM-DD`.
pub fn is_date_only(s: &str) -> bool {
    s.len() == 10 && NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

/// The wall clock of an instant, in its own offset, to the minute.
pub fn wall_clock(instant: &DateTime<FixedOffset>) -> String {
    instant.naive_local().format(WALL_FORMAT).to_string()
}

/// RFC 3339 with the numeric offset (never `Z`), fractions only when present.
pub fn instant_text(instant: &DateTime<FixedOffset>) -> String {
    instant.to_rfc3339_opts(SecondsFormat::AutoSi, false)
}

/// Splits a model value for writing.
pub fn split(value: &str) -> DateParts {
    if is_date_only(value) {
        return DateParts::Date(value.to_string());
    }
    match DateTime::parse_from_rfc3339(value) {
        Ok(instant) => DateParts::WallAndInstant {
            wall: wall_clock(&instant),
            instant: instant_text(&instant),
        },
        Err(_) => DateParts::Other(value.to_string()),
    }
}

fn parse_wall(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s, WALL_FORMAT)
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S"))
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f"))
        .ok()
}

/// Reads the wall-clock key and its instant companion back into one value.
pub fn join(wall: &str, instant: Option<&str>, zone: &dyn WallClockZone) -> ReadDate {
    let stored = instant.and_then(|s| DateTime::parse_from_rfc3339(s).ok());
    if is_date_only(wall) {
        return ReadDate {
            value: wall.to_string(),
            // A time was removed in Obsidian: the companion must go.
            needs_rewrite: instant.is_some(),
        };
    }
    if let Some(naive) = parse_wall(wall) {
        let naive = naive
            .with_second(0)
            .and_then(|n| n.with_nanosecond(0))
            .unwrap_or(naive);
        return match stored {
            Some(stored) if wall_clock(&stored) == naive.format(WALL_FORMAT).to_string() => {
                ReadDate {
                    value: instant.unwrap_or_default().to_string(),
                    needs_rewrite: false,
                }
            }
            Some(stored) => ReadDate {
                value: at_offset(naive, *stored.offset()),
                needs_rewrite: true,
            },
            None => ReadDate {
                value: at_offset(naive, zone.offset_at(naive)),
                needs_rewrite: true,
            },
        };
    }
    if let Ok(instant) = DateTime::parse_from_rfc3339(wall) {
        // An instant written where the wall clock belongs (by hand, or an
        // older writer): kept exactly, then split at the next write.
        return ReadDate {
            value: instant_text(&instant),
            needs_rewrite: true,
        };
    }
    ReadDate {
        value: wall.to_string(),
        needs_rewrite: false,
    }
}

fn at_offset(naive: NaiveDateTime, offset: FixedOffset) -> String {
    match offset.from_local_datetime(&naive).single() {
        Some(instant) => instant_text(&instant),
        None => naive.format(WALL_FORMAT).to_string(),
    }
}

/// Two model values denote the same date or instant (N11: instants compared
/// to the second, `Z` ≡ `+00:00`).
pub fn same_date(a: &str, b: &str) -> bool {
    match (
        DateTime::parse_from_rfc3339(a),
        DateTime::parse_from_rfc3339(b),
    ) {
        (Ok(x), Ok(y)) => x.timestamp() == y.timestamp(),
        _ => a == b,
    }
}

// ------------------------------------------------------------ leaf instants
//
// A leaf's `created` and `published` are always instants, never a date
// alone; and reading a note Obsidian wrote is not an edit (§ 1.3), so these
// two functions tell an edit made in Obsidian apart from a pair that is only
// incomplete.

/// An RFC 3339 instant (`…T09:30:00+01:00`, `…Z`, fractions or not).
pub fn parse_instant(text: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(text.trim()).ok()
}

/// A wall clock as Obsidian writes it — `YYYY-MM-DDTHH:mm`, with seconds or
/// a space accepted — or a date alone (midnight).
pub fn parse_wall_clock(text: &str) -> Option<NaiveDateTime> {
    let text = text.trim();
    parse_wall(text)
        .or_else(|| NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").ok())
        .or_else(|| NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").ok())
        .or_else(|| {
            NaiveDate::parse_from_str(text, "%Y-%m-%d")
                .ok()
                .and_then(|day| day.and_hms_opt(0, 0, 0))
        })
}

/// A leaf date read from its pair (`created` + `pinkha_created`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstantRead {
    /// The instant, RFC 3339, in the stored offset.
    pub value: String,
    /// The wall clock was changed in Obsidian: the change won (read in the
    /// stored offset), and both keys must be written again.
    pub edited_outside: bool,
}

/// Reads a leaf date pair (§ 16). `zone` serves only a wall clock with no
/// stored instant beside it (a note written by Obsidian).
pub fn read_instant_pair(
    wall: Option<&str>,
    exact: Option<&str>,
    zone: &dyn WallClockZone,
) -> Option<InstantRead> {
    if let Some(stored) = exact.and_then(parse_instant) {
        let unchanged = InstantRead {
            value: exact.unwrap_or_default().trim().to_string(),
            edited_outside: false,
        };
        let Some(typed) = wall.and_then(parse_wall_clock) else {
            return Some(unchanged);
        };
        if typed.format(WALL_FORMAT).to_string() == wall_clock(&stored) {
            return Some(unchanged);
        }
        // Read in the STORED offset, never the current zone: only then is the
        // result the same wherever the file is opened.
        let edited = stored.offset().from_local_datetime(&typed).single()?;
        return Some(InstantRead {
            value: instant_text(&edited),
            edited_outside: true,
        });
    }
    let wall = wall?;
    if parse_instant(wall).is_some() {
        // An instant in the wall-clock key (files written before § 16).
        return Some(InstantRead {
            value: wall.trim().to_string(),
            edited_outside: false,
        });
    }
    let typed = parse_wall_clock(wall)?;
    let instant = zone.offset_at(typed).from_local_datetime(&typed).single()?;
    Some(InstantRead {
        value: instant_text(&instant),
        edited_outside: false,
    })
}

/// The two keys of a leaf date: `(wall clock, instant)`. An instant in UTC —
/// as the app's clocks give it, with no offset chosen yet — is first moved to
/// the offset `localize_in` has at that instant; any other offset is kept.
/// `None` when `value` is not an instant.
pub fn write_instant_pair(
    value: &str,
    localize_in: Option<&dyn WallClockZone>,
) -> Option<(String, String)> {
    let mut instant = parse_instant(value)?;
    if let Some(zone) = localize_in
        && instant.offset().local_minus_utc() == 0
    {
        let offset = zone.offset_at_instant(instant.with_timezone(&Utc));
        instant = instant.with_timezone(&offset);
    }
    Some((wall_clock(&instant), instant_text(&instant)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paris() -> FixedOffset {
        FixedOffset::east_opt(3600).unwrap()
    }

    fn montreal() -> FixedOffset {
        FixedOffset::west_opt(5 * 3600).unwrap()
    }

    // Fixed offsets: Paris in winter and in summer, Montreal in winter. The
    // DST changes themselves are tested with rule-based zones in
    // `tests/integration_vault_leaf_properties.rs`.
    #[allow(non_upper_case_globals)]
    const Paris: FixedOffset = match FixedOffset::east_opt(3600) {
        Some(offset) => offset,
        None => panic!("valid offset"),
    };
    #[allow(non_upper_case_globals)]
    const ParisSummer: FixedOffset = match FixedOffset::east_opt(7200) {
        Some(offset) => offset,
        None => panic!("valid offset"),
    };
    #[allow(non_upper_case_globals)]
    const Montreal: FixedOffset = match FixedOffset::west_opt(5 * 3600) {
        Some(offset) => offset,
        None => panic!("valid offset"),
    };

    #[test]
    fn a_utc_instant_is_written_in_the_offset_of_the_writing_zone() {
        let pair = write_instant_pair("2026-12-16T08:30:00.123+00:00", Some(&Paris));
        assert_eq!(
            pair,
            Some((
                "2026-12-16T09:30".to_string(),
                "2026-12-16T09:30:00.123+01:00".to_string()
            ))
        );
        let pair = write_instant_pair("2026-07-01T08:30:00Z", Some(&ParisSummer));
        assert_eq!(
            pair,
            Some((
                "2026-07-01T10:30".to_string(),
                "2026-07-01T10:30:00+02:00".to_string()
            ))
        );
        let kept = write_instant_pair("2026-12-16T09:30:00+01:00", Some(&Montreal));
        assert_eq!(
            kept.map(|(_, exact)| exact).as_deref(),
            Some("2026-12-16T09:30:00+01:00")
        );
        assert!(write_instant_pair("not a date", None).is_none());
    }

    #[test]
    fn a_leaf_date_read_elsewhere_is_not_an_edit() {
        let read = read_instant_pair(
            Some("2026-12-16T09:30"),
            Some("2026-12-16T09:30:00+01:00"),
            &Montreal,
        );
        assert_eq!(
            read,
            Some(InstantRead {
                value: "2026-12-16T09:30:00+01:00".into(),
                edited_outside: false
            })
        );
        let edited = read_instant_pair(
            Some("2026-12-16T11:00"),
            Some("2026-12-16T09:30:00.5+01:00"),
            &Montreal,
        );
        assert_eq!(
            edited,
            Some(InstantRead {
                value: "2026-12-16T11:00:00+01:00".into(),
                edited_outside: true
            })
        );
    }

    #[test]
    fn a_leaf_wall_clock_alone_takes_the_offset_of_the_reading_zone() {
        let value = |wall: Option<&str>, exact: Option<&str>| {
            read_instant_pair(wall, exact, &Paris).map(|r| r.value)
        };
        assert_eq!(
            value(Some("2026-07-01T10:30"), None).as_deref(),
            Some("2026-07-01T10:30:00+01:00")
        );
        assert_eq!(
            value(Some("2026-12-01"), None).as_deref(),
            Some("2026-12-01T00:00:00+01:00")
        );
        assert_eq!(
            value(Some("2026-12-16T09:30:00Z"), None).as_deref(),
            Some("2026-12-16T09:30:00Z")
        );
        assert_eq!(value(Some("soon"), None), None);
        assert_eq!(value(None, None), None);
        assert_eq!(
            value(None, Some("2026-12-16T09:30:00+01:00")).as_deref(),
            Some("2026-12-16T09:30:00+01:00")
        );
        let garbage = read_instant_pair(Some("??"), Some("2026-12-16T09:30:00+01:00"), &Paris);
        assert!(garbage.is_some_and(|r| !r.edited_outside));
        assert!(parse_wall_clock("2026-10-25 02:30:10").is_some());
    }

    #[test]
    fn local_zone_gives_an_offset_at_an_instant() {
        let instant = parse_instant("2026-07-01T00:00:00Z").map(|i| i.with_timezone(&Utc));
        assert_eq!(
            instant.map(|i| LocalZone.offset_at_instant(i).local_minus_utc().abs() <= 14 * 3600),
            Some(true)
        );
        assert_eq!(
            instant.map(|i| Paris.offset_at_instant(i).local_minus_utc()),
            Some(3600)
        );
    }

    #[test]
    fn splits_values() {
        assert_eq!(split("2026-02-20"), DateParts::Date("2026-02-20".into()));
        assert_eq!(
            split("2026-12-16T09:30:00.123+01:00"),
            DateParts::WallAndInstant {
                wall: "2026-12-16T09:30".into(),
                instant: "2026-12-16T09:30:00.123+01:00".into()
            }
        );
        assert_eq!(
            split("2026-12-16T08:30:00Z"),
            DateParts::WallAndInstant {
                wall: "2026-12-16T08:30".into(),
                instant: "2026-12-16T08:30:00+00:00".into()
            }
        );
        assert_eq!(split("soon"), DateParts::Other("soon".into()));
        assert_eq!(split("2026-02-30"), DateParts::Other("2026-02-30".into()));
    }

    #[test]
    fn an_untouched_pair_reads_the_instant_in_any_zone() {
        let instant = "2026-12-16T09:30:00.123+01:00";
        for zone in [paris(), montreal()] {
            assert_eq!(
                join("2026-12-16T09:30", Some(instant), &zone),
                ReadDate {
                    value: instant.into(),
                    needs_rewrite: false
                }
            );
        }
    }

    #[test]
    fn an_edited_wall_clock_wins_in_the_stored_offset() {
        let read = join(
            "2026-12-16T11:00",
            Some("2026-12-16T09:30:00+01:00"),
            &montreal(),
        );
        assert_eq!(read.value, "2026-12-16T11:00:00+01:00");
        assert!(read.needs_rewrite);
        // Seconds typed in Obsidian are dropped from the comparison.
        let read = join(
            "2026-12-16T09:30:59",
            Some("2026-12-16T09:30:00+01:00"),
            &montreal(),
        );
        assert!(!read.needs_rewrite);
    }

    #[test]
    fn a_lone_wall_clock_takes_the_readers_offset() {
        let read = join("2026-12-16T09:30", None, &montreal());
        assert_eq!(read.value, "2026-12-16T09:30:00-05:00");
        assert!(read.needs_rewrite);
        let read = join("2026-12-16T09:30", Some("garbage"), &paris());
        assert_eq!(read.value, "2026-12-16T09:30:00+01:00");
    }

    #[test]
    fn other_shapes() {
        assert_eq!(
            join("2026-02-20", Some("2026-02-20T10:00:00+01:00"), &paris()),
            ReadDate {
                value: "2026-02-20".into(),
                needs_rewrite: true
            }
        );
        assert_eq!(
            join("2026-02-20T10:00:00Z", None, &paris()),
            ReadDate {
                value: "2026-02-20T10:00:00+00:00".into(),
                needs_rewrite: true
            }
        );
        assert_eq!(
            join("next week", None, &paris()),
            ReadDate {
                value: "next week".into(),
                needs_rewrite: false
            }
        );
    }

    #[test]
    fn local_zone_gives_an_offset() {
        let wall = NaiveDateTime::parse_from_str("2026-06-01T12:00", WALL_FORMAT);
        assert!(wall.is_ok());
        if let Ok(wall) = wall {
            let offset = LocalZone.offset_at(wall);
            assert!(offset.local_minus_utc().abs() <= 14 * 3600);
        }
    }

    #[test]
    fn compares_instants() {
        assert!(same_date(
            "2026-12-16T08:30:00Z",
            "2026-12-16T09:30:00.5+01:00"
        ));
        assert!(!same_date("2026-12-16T08:30:00Z", "2026-12-16T08:31:00Z"));
        assert!(same_date("2026-02-20", "2026-02-20"));
        assert!(!same_date("2026-02-20", "2026-02-21"));
    }
}
