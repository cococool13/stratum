//! Zero-dependency UTC timestamps with RFC-3339 serialization and local calendar formatting.
//! Replaces `chrono` + `iana-time-zone` + `num-traits` + `core-foundation-sys`.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// A UTC instant stored as seconds since the Unix epoch (1970-01-01T00:00:00Z) plus subsecond
/// nanoseconds (`0..1_000_000_000`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp {
    secs: i64,
    nanos: u32,
}

impl Timestamp {
    /// Current wall-clock UTC time.
    pub fn now() -> Self {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(d) => Self { secs: d.as_secs().cast_signed(), nanos: d.subsec_nanos() },
            Err(e) => {
                let d = e.duration();
                let s = d.as_secs().cast_signed();
                let n = d.subsec_nanos();
                if n == 0 {
                    Self { secs: -s, nanos: 0 }
                } else {
                    Self { secs: -s - 1, nanos: 1_000_000_000 - n }
                }
            }
        }
    }

    /// Breaks this timestamp into `(year, month 1..=12, day 1..=31, hour, min, sec)` in UTC.
    pub fn utc_parts(self) -> (i32, u8, u8, u8, u8, u8) {
        let days = self.secs.div_euclid(86_400);
        let sod = self.secs.rem_euclid(86_400) as u32;
        let (y, m, d) = civil_from_days(days);
        let hour = (sod / 3600) as u8;
        let min = ((sod % 3600) / 60) as u8;
        let sec = (sod % 60) as u8;
        (y, m, d, hour, min, sec)
    }

    /// Formats RFC-3339 UTC into a stack buffer for standard 4-digit years (`0000..=9999`),
    /// returning `Some(len)` with zero heap allocations.
    #[inline]
    fn fmt_rfc3339_stack(self, buf: &mut [u8; 32]) -> Option<usize> {
        let (y, m, d, h, min, s) = self.utc_parts();
        if !(0..=9999).contains(&y) {
            return None;
        }
        let mut i = 0usize;
        let push_digits = |buf: &mut [u8; 32], i: &mut usize, mut n: u32, width: usize| {
            let end = *i + width;
            for pos in (*i..end).rev() {
                buf[pos] = b'0' + (n % 10) as u8;
                n /= 10;
            }
            *i = end;
        };
        push_digits(buf, &mut i, y as u32, 4);
        buf[i] = b'-';
        i += 1;
        push_digits(buf, &mut i, u32::from(m), 2);
        buf[i] = b'-';
        i += 1;
        push_digits(buf, &mut i, u32::from(d), 2);
        buf[i] = b'T';
        i += 1;
        push_digits(buf, &mut i, u32::from(h), 2);
        buf[i] = b':';
        i += 1;
        push_digits(buf, &mut i, u32::from(min), 2);
        buf[i] = b':';
        i += 1;
        push_digits(buf, &mut i, u32::from(s), 2);
        if self.nanos != 0 {
            buf[i] = b'.';
            i += 1;
            if self.nanos.is_multiple_of(1_000_000) {
                push_digits(buf, &mut i, self.nanos / 1_000_000, 3);
            } else if self.nanos.is_multiple_of(1_000) {
                push_digits(buf, &mut i, self.nanos / 1_000, 6);
            } else {
                push_digits(buf, &mut i, self.nanos, 9);
            }
        }
        buf[i] = b'Z';
        i += 1;
        Some(i)
    }

    /// Formats as RFC-3339 UTC, matching `chrono::DateTime<Utc>` (`SecondsFormat::AutoSi`, `Z`).
    pub fn to_rfc3339(self) -> String {
        let mut buf = [0u8; 32];
        if let Some(len) = self.fmt_rfc3339_stack(&mut buf) {
            return std::str::from_utf8(&buf[..len]).unwrap_or("").to_owned();
        }
        let (y, m, d, h, min, s) = self.utc_parts();
        let year = if y < 0 { format!("-{:04}", y.unsigned_abs()) } else { format!("+{y}") };
        if self.nanos == 0 {
            format!("{year}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}Z")
        } else if self.nanos.is_multiple_of(1_000_000) {
            format!("{year}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}.{:03}Z", self.nanos / 1_000_000)
        } else if self.nanos.is_multiple_of(1_000) {
            format!("{year}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}.{:06}Z", self.nanos / 1_000)
        } else {
            format!("{year}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}.{:09}Z", self.nanos)
        }
    }

    /// Formats as `YYYY-MM-DD-HHMMSS` in UTC for backup filenames.
    pub fn format_file_stamp(self) -> String {
        let (y, m, d, h, min, s) = self.utc_parts();
        format!("{y:04}-{m:02}-{d:02}-{h:02}{min:02}{s:02}")
    }

    /// Formats as `YYYY-MM-DD` in the machine's local timezone (for `stratum status`).
    pub fn local_date(self) -> String {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::SYSTEMTIME;
            use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTimeEx;
            let (y, m, d, h, min, s) = self.utc_parts();
            if let Ok(year) = u16::try_from(y) {
                let utc = SYSTEMTIME {
                    wYear: year,
                    wMonth: u16::from(m),
                    wDayOfWeek: 0,
                    wDay: u16::from(d),
                    wHour: u16::from(h),
                    wMinute: u16::from(min),
                    wSecond: u16::from(s),
                    wMilliseconds: (self.nanos / 1_000_000) as u16,
                };
                // SAFETY: plain out struct; null dynamic timezone uses Windows' historical DST rules.
                let mut local: SYSTEMTIME = unsafe { std::mem::zeroed() };
                if unsafe { SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut local) } != 0 {
                    return format!("{:04}-{:02}-{:02}", local.wYear, local.wMonth, local.wDay);
                }
            }
            format!("{y:04}-{m:02}-{d:02}")
        }
        #[cfg(unix)]
        {
            // POSIX `struct tm` always begins with six `c_int` fields: sec, min, hour, mday, mon, year.
            #[repr(C)]
            struct Tm {
                sec: std::ffi::c_int,
                min: std::ffi::c_int,
                hour: std::ffi::c_int,
                mday: std::ffi::c_int,
                mon: std::ffi::c_int,
                year: std::ffi::c_int,
                _pad: [u64; 8],
            }
            unsafe extern "C" {
                fn localtime_r(timep: *const std::ffi::c_long, result: *mut Tm) -> *mut Tm;
            }
            #[allow(irrefutable_let_patterns)]
            if let Ok(secs) = std::ffi::c_long::try_from(self.secs) {
                // SAFETY: `Tm` is generously padded past every POSIX `struct tm` layout and initialized.
                let mut tm: Tm = unsafe { std::mem::zeroed() };
                if !unsafe { localtime_r(&secs, &mut tm) }.is_null() {
                    return format!("{:04}-{:02}-{:02}", i64::from(tm.year) + 1900, tm.mon + 1, tm.mday);
                }
            }
            let (y, m, d, _, _, _) = self.utc_parts();
            format!("{y:04}-{m:02}-{d:02}")
        }
        #[cfg(not(any(windows, unix)))]
        {
            let (y, m, d, _, _, _) = self.utc_parts();
            format!("{y:04}-{m:02}-{d:02}")
        }
    }

    /// Parses an RFC-3339 timestamp (`YYYY-MM-DDTHH:MM:SS[.frac](Z|+HH:MM|-HH:MM)`).
    pub fn parse_rfc3339(s: &str) -> Result<Self, &'static str> {
        let b = s.as_bytes();
        if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' {
            return Err("invalid RFC-3339 timestamp");
        }
        let y = parse_u32(&b[0..4])? as i32;
        let m = parse_u32(&b[5..7])? as u8;
        let d = parse_u32(&b[8..10])? as u8;
        let h = parse_u32(&b[11..13])? as u8;
        let min = parse_u32(&b[14..16])? as u8;
        let sec = parse_u32(&b[17..19])? as u8;
        if !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) || h > 23 || min > 59 || sec > 59 {
            return Err("timestamp out of range");
        }
        let mut pos = 19usize;
        let mut nanos = 0u32;
        if pos < b.len() && b[pos] == b'.' {
            pos += 1;
            let start = pos;
            let mut scale = 100_000_000u32;
            while pos < b.len() && b[pos].is_ascii_digit() {
                if scale > 0 {
                    nanos += u32::from(b[pos] - b'0') * scale;
                    scale /= 10;
                }
                pos += 1;
            }
            if pos == start {
                return Err("empty fractional seconds");
            }
        }
        let tz_offset_secs: i64 = if pos + 1 == b.len() && matches!(b[pos], b'Z' | b'z') {
            0
        } else if pos + 6 == b.len() && matches!(b[pos], b'+' | b'-') && b[pos + 3] == b':' {
            let sign = if b[pos] == b'+' { 1i64 } else { -1i64 };
            let tzh = parse_u32(&b[pos + 1..pos + 3])?;
            let tzm = parse_u32(&b[pos + 4..pos + 6])?;
            if tzh > 23 || tzm > 59 {
                return Err("timezone offset out of range");
            }
            sign * (i64::from(tzh) * 3600 + i64::from(tzm) * 60)
        } else {
            return Err("invalid RFC-3339 timezone");
        };
        let days = days_from_civil(y, m, d);
        let secs = days * 86_400 + i64::from(h) * 3600 + i64::from(min) * 60 + i64::from(sec) - tz_offset_secs;
        Ok(Self { secs, nanos })
    }
}

fn parse_u32(bytes: &[u8]) -> Result<u32, &'static str> {
    let mut n = 0u32;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return Err("expected digit in timestamp");
        }
        n = n * 10 + u32::from(b - b'0');
    }
    Ok(n)
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u8) -> u8 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap(y) { 29 } else { 28 },
        _ => 0,
    }
}

/// Howard Hinnant's civil-from-days algorithm (proleptic Gregorian calendar, exact for all dates).
fn civil_from_days(z: i64) -> (i32, u8, u8) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
    let y = (y + i64::from(m <= 2)) as i32;
    (y, m, d)
}

/// Howard Hinnant's days-from-civil algorithm (inverse of `civil_from_days`).
fn days_from_civil(y: i32, m: u8, d: u8) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u64;
    let m = u64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + u64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_rfc3339())
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut buf = [0u8; 32];
        if let Some(len) = self.fmt_rfc3339_stack(&mut buf) {
            let text = std::str::from_utf8(&buf[..len]).unwrap_or("");
            return serializer.serialize_str(text);
        }
        serializer.serialize_str(&self.to_rfc3339())
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = Timestamp;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an RFC-3339 timestamp")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Timestamp, E> {
                Timestamp::parse_rfc3339(v).map_err(E::custom)
            }
        }
        deserializer.deserialize_str(Visitor)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_roundtrips_and_handles_leap_years_and_offsets() {
        for s in [
            "1970-01-01T00:00:00Z",
            "2000-02-29T12:34:56Z",
            "2024-02-29T23:59:59.123Z",
            "2026-01-01T00:00:00.123456Z",
            "2026-12-31T23:59:59.123456789Z",
        ] {
            let ts = Timestamp::parse_rfc3339(s).unwrap();
            assert_eq!(ts.to_rfc3339(), s);
            let json = serde_json::to_string(&ts).unwrap();
            assert_eq!(json, format!("\"{s}\""));
            assert_eq!(serde_json::from_str::<Timestamp>(&json).unwrap(), ts);
        }
        // Offset conversion
        let off = Timestamp::parse_rfc3339("2026-06-15T10:30:00+05:30").unwrap();
        assert_eq!(off.to_rfc3339(), "2026-06-15T05:00:00Z");
        let neg = Timestamp::parse_rfc3339("2026-06-15T20:00:00-05:00").unwrap();
        assert_eq!(neg.to_rfc3339(), "2026-06-16T01:00:00Z");
        // Invalid calendar dates
        assert!(Timestamp::parse_rfc3339("2025-02-29T00:00:00Z").is_err());
        assert!(Timestamp::parse_rfc3339("2100-02-29T00:00:00Z").is_err());
        assert!(Timestamp::parse_rfc3339("2026-13-01T00:00:00Z").is_err());
        // Local date sanity
        let now = Timestamp::now();
        let ld = now.local_date();
        assert_eq!(ld.len(), 10);
        assert_eq!(&ld[4..5], "-");
        assert_eq!(&ld[7..8], "-");
    }
}
