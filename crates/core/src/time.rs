use std::time::{SystemTime, UNIX_EPOCH};

/// Current UTC Unix timestamp in whole milliseconds.
pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

/// Current UTC timestamp formatted as RFC 3339 with millisecond precision (`YYYY-MM-DDTHH:MM:SS.mmmZ`).
pub fn now_rfc3339() -> String {
    format_unix_ms(now_unix_ms())
}

/// Formats UTC Unix milliseconds as RFC 3339 (`YYYY-MM-DDTHH:MM:SS.mmmZ`) using Howard Hinnant's civil-date algorithm.
pub fn format_unix_ms(unix_ms: i64) -> String {
    let total_secs = unix_ms.div_euclid(1000);
    let ms = unix_ms.rem_euclid(1000);
    let days = total_secs.div_euclid(86_400);
    let secs_of_day = total_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{ms:03}Z")
}

/// Formats Unix nanoseconds (common in OpenTelemetry OTLP spans) as RFC 3339.
pub fn format_unix_nanos(unix_ns: u128) -> String {
    let ms = (unix_ns / 1_000_000).min(i64::MAX as u128) as i64;
    format_unix_ms(ms)
}

/// Compact UTC stamp (`YYYYMMDDHHMMSSmmm`) safe for filenames on all operating systems.
pub fn now_filename_stamp() -> String {
    let unix_ms = now_unix_ms();
    let total_secs = unix_ms.div_euclid(1000);
    let ms = unix_ms.rem_euclid(1000);
    let days = total_secs.div_euclid(86_400);
    let secs_of_day = total_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}{month:02}{day:02}{hour:02}{minute:02}{second:02}{ms:03}")
}

/// Returns RFC 3339 timestamp `days` prior to now.
pub fn rfc3339_days_ago(days: i64) -> String {
    let delta_ms = days.max(0).saturating_mul(86_400_000);
    format_unix_ms(now_unix_ms().saturating_sub(delta_ms))
}

/// Parses an RFC 3339 timestamp (`Z` or `±HH:MM` offset, optional fractional seconds) into Unix milliseconds.
pub fn parse_rfc3339_to_unix_ms(input: &str) -> Option<i64> {
    let s = input.trim();
    if s.len() < 20 {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    if s.as_bytes().get(4)? != &b'-' {
        return None;
    }
    let month: i64 = s.get(5..7)?.parse().ok()?;
    if s.as_bytes().get(7)? != &b'-' {
        return None;
    }
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let sep = *s.as_bytes().get(10)?;
    if sep != b'T' && sep != b't' && sep != b' ' {
        return None;
    }
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    if s.as_bytes().get(13)? != &b':' {
        return None;
    }
    let minute: i64 = s.get(14..16)?.parse().ok()?;
    if s.as_bytes().get(16)? != &b':' {
        return None;
    }
    let second: i64 = s.get(17..19)?.parse().ok()?;

    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }

    let mut rest = &s[19..];
    let mut frac_ms: i64 = 0;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let digit_len = after_dot.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digit_len == 0 {
            return None;
        }
        let frac = &after_dot[..digit_len];
        let mut ms_buf = String::with_capacity(3);
        for i in 0..3 {
            ms_buf.push(frac.as_bytes().get(i).copied().unwrap_or(b'0') as char);
        }
        frac_ms = ms_buf.parse().ok()?;
        rest = &after_dot[digit_len..];
    }

    let offset_secs: i64 = if rest == "Z" || rest == "z" {
        0
    } else if rest.len() == 6 && (rest.starts_with('+') || rest.starts_with('-')) {
        let sign = if rest.starts_with('+') { 1 } else { -1 };
        let oh: i64 = rest.get(1..3)?.parse().ok()?;
        if rest.as_bytes().get(3)? != &b':' {
            return None;
        }
        let om: i64 = rest.get(4..6)?.parse().ok()?;
        if oh > 23 || om > 59 {
            return None;
        }
        sign * (oh * 3600 + om * 60)
    } else {
        return None;
    };

    let days = days_from_civil(year, month as u32, day as u32);
    let secs = days
        .checked_mul(86_400)?
        .checked_add(hour * 3600 + minute * 60 + second)?
        .checked_sub(offset_secs)?;
    secs.checked_mul(1000)?.checked_add(frac_ms)
}

/// Howard Hinnant's `civil_from_days` algorithm (exact across Gregorian calendar).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m as u32, d as u32)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = m as u64;
    let d = d as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_rfc3339_and_offsets() {
        assert_eq!(format_unix_ms(0), "1970-01-01T00:00:00.000Z");
        let ts = "2026-12-30T07:30:15.425Z";
        let ms = parse_rfc3339_to_unix_ms(ts).unwrap();
        assert_eq!(format_unix_ms(ms), ts);

        let with_offset = parse_rfc3339_to_unix_ms("2026-12-30T13:00:15.425+05:30").unwrap();
        assert_eq!(with_offset, ms);
    }

    #[test]
    fn handles_leap_day() {
        let leap = parse_rfc3339_to_unix_ms("2024-02-29T12:00:00Z").unwrap();
        assert_eq!(format_unix_ms(leap), "2024-02-29T12:00:00.000Z");
    }
}
