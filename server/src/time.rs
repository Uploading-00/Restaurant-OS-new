//! Restaurant business time (ROS-LOC-002).
//!
//! `restaurant_settings.timezone` holds an IANA zone name such as
//! `Africa/Casablanca`. Local day boundaries are resolved through the bundled
//! TZDB, so historical and seasonal UTC offsets (Morocco's Ramadan shift, DST
//! changes) are honoured instead of a fixed offset. Events stay stored as UTC
//! timestamps; only day windows and business dates are interpreted locally.

use chrono::{DateTime, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

/// Parse and validate an IANA zone name. Callers that persist a zone
/// (Settings, Setup) use this so an unknown name is rejected rather than
/// silently becoming UTC.
pub(crate) fn parse(name: &str) -> Result<Tz, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("timezone is required (IANA name, e.g. Africa/Casablanca)".to_string());
    }
    name.parse::<Tz>()
        .map_err(|_| format!("unknown IANA time zone '{name}'"))
}

/// Read path: a stored zone that cannot be parsed degrades to UTC, so existing
/// reports stay available instead of failing every request.
pub(crate) fn parse_or_utc(name: &str) -> Tz {
    name.trim().parse::<Tz>().unwrap_or(chrono_tz::UTC)
}

/// Local calendar date of an instant in the restaurant's zone.
pub(crate) fn local_date(at: DateTime<Utc>, tz: Tz) -> NaiveDate {
    at.with_timezone(&tz).date_naive()
}

/// Map local wall-clock time back to UTC. A DST gap resolves to the first
/// existing instant after the transition; an ambiguous hour (repeated during a
/// fall-back) resolves to its first occurrence, so a day window is always
/// well defined.
fn resolve_local(naive: NaiveDateTime, tz: Tz) -> DateTime<Utc> {
    match tz.from_local_datetime(&naive) {
        LocalResult::Single(t) => t.with_timezone(&Utc),
        LocalResult::Ambiguous(first, _second) => first.with_timezone(&Utc),
        LocalResult::None => {
            let mut candidate = naive;
            for _ in 0..3 {
                candidate += chrono::Duration::hours(1);
                if let Some(t) = tz.from_local_datetime(&candidate).earliest() {
                    return t.with_timezone(&Utc);
                }
            }
            naive.and_utc()
        }
    }
}

/// UTC instant of local midnight starting `date`.
pub(crate) fn day_start_utc(date: NaiveDate, tz: Tz) -> DateTime<Utc> {
    let midnight = NaiveTime::from_hms_opt(0, 0, 0).expect("00:00:00 is valid");
    resolve_local(NaiveDateTime::new(date, midnight), tz)
}

/// UTC half-open window `[date, date+1)` for a local business day.
pub(crate) fn day_bounds_utc(date: NaiveDate, tz: Tz) -> (DateTime<Utc>, DateTime<Utc>) {
    (
        day_start_utc(date, tz),
        day_start_utc(date + chrono::Duration::days(1), tz),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, Offset, Timelike};
    use std::collections::HashSet;

    fn utc(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn unknown_zone_is_rejected_on_write_and_read_as_utc() {
        assert!(parse("Mars/Olympus").is_err());
        assert!(parse("  ").is_err());
        assert_eq!(parse_or_utc("Mars/Olympus"), chrono_tz::UTC);
        assert_eq!(parse_or_utc(""), chrono_tz::UTC);
        assert!(parse("Africa/Casablanca").is_ok());
    }

    #[test]
    fn local_date_uses_the_zone_not_utc() {
        let tz = parse("Africa/Casablanca").unwrap();
        let at = utc("2026-01-15T23:30:00Z");
        assert_eq!(local_date(at, tz), date(2026, 1, 16));
        assert_eq!(local_date(at, chrono_tz::UTC), date(2026, 1, 15));
    }

    #[test]
    fn every_business_day_starts_at_local_midnight_and_windows_tile() {
        let tz = parse("Africa/Casablanca").unwrap();
        let mut offsets = HashSet::new();
        let mut day = date(2026, 1, 1);
        while day.year() == 2026 {
            let (start, end) = day_bounds_utc(day, tz);
            let local = start.with_timezone(&tz);
            assert_eq!(local.date_naive(), day);
            assert_eq!(
                local.hour(),
                0,
                "day {day} does not start at local midnight"
            );
            assert!(end > start, "day {day} has an empty window");
            let next = day + chrono::Duration::days(1);
            if next.year() == 2026 {
                assert_eq!(end, day_bounds_utc(next, tz).0, "window gap after {day}");
            }
            offsets.insert(local.offset().fix().local_minus_utc());
            day = next;
        }
        // Morocco shifts between UTC+1 and UTC+0 around Ramadan; a fixed
        // +3600 offset would put one of those midnights on the wrong day.
        assert!(
            offsets.len() > 1,
            "expected the zone to use more than one UTC offset in 2026, got {offsets:?}"
        );
    }

    #[test]
    fn dst_gap_resolves_forward_instead_of_panicking() {
        // Any zone with a spring-forward gap at 02:00 must still produce a
        // real instant for local midnight (midnight is never in the gap
        // itself, but the helper must be total).
        let tz = parse("Europe/Paris").unwrap();
        let (start, end) = day_bounds_utc(date(2026, 3, 29), tz);
        assert!(end > start);
        assert_eq!(start.with_timezone(&tz).date_naive(), date(2026, 3, 29));
    }
}
