use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime;

const MAX_LOG_BYTES: u64 = 1_048_576; // 1 MB rotation limit

static LOGGER: OnceLock<Mutex<LogWriter>> = OnceLock::new();

struct LogWriter {
    path: PathBuf,
}

impl LogWriter {
    fn write_line(&mut self, line: &str) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(meta) = fs::metadata(&self.path) {
            if meta.len() >= MAX_LOG_BYTES {
                let backup = self.path.with_extension("log.1");
                let _ = fs::remove_file(&backup);
                let _ = fs::rename(&self.path, &backup);
            }
        }
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&self.path) {
            let _ = writeln!(file, "{}", line);
        }
    }
}

pub fn init(dir: &Path) {
    let path = dir.join("slotlock.log");
    let _ = LOGGER.set(Mutex::new(LogWriter { path }));
}

/// Logs an event with timestamp, app name, and decision/message.
/// Never pass window titles or URLs (privacy requirement).
pub fn info(event: &str, app: Option<&str>, detail: &str) {
    write_record("INFO", event, app, detail);
}

pub fn warn(event: &str, app: Option<&str>, detail: &str) {
    write_record("WARN", event, app, detail);
}

pub fn error(event: &str, app: Option<&str>, detail: &str) {
    write_record("ERROR", event, app, detail);
}

fn write_record(level: &str, event: &str, app: Option<&str>, detail: &str) {
    let ts = format_utc_now();
    let line = match app {
        Some(a) => format!("{} [{}] event={} app={} {}", ts, level, event, a, detail),
        None => format!("{} [{}] event={} {}", ts, level, event, detail),
    };
    if let Some(lock) = LOGGER.get() {
        if let Ok(mut guard) = lock.lock() {
            guard.write_line(&line);
        }
    }
}

pub fn install_panic_hook(dir: PathBuf) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".to_string());
        let loc = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        error("panic", None, &format!("at={} msg={}", loc, msg));
        // Clear active session lock on panic so a crash never traps the user.
        let session_path = dir.join("session.json");
        let _ = fs::remove_file(session_path);
        prev(info);
    }));
}

pub fn unix_seconds_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn format_utc_now() -> String {
    format_utc_ts(unix_seconds_now())
}

pub fn format_utc_ts(epoch_secs: u64) -> String {
    let (year, month, day, hour, min, sec) = decompose_utc(epoch_secs);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year, month, day, hour, min, sec
    )
}

#[allow(dead_code)]
pub fn format_utc_date(epoch_secs: u64) -> String {
    let (year, month, day, _, _, _) = decompose_utc(epoch_secs);
    format!("{:04}-{:02}-{:02}", year, month, day)
}

/// Converts Unix epoch seconds to Windows local `(year, month, day, hour, minute, second)`.
pub fn decompose_local(epoch_secs: u64) -> (i32, u32, u32, u32, u32, u32) {
    let (y, m, d, h, min, s) = decompose_utc(epoch_secs);
    let utc_st = SYSTEMTIME {
        wYear: y.clamp(1601, 9999) as u16,
        wMonth: m as u16,
        wDayOfWeek: 0,
        wDay: d as u16,
        wHour: h as u16,
        wMinute: min as u16,
        wSecond: s as u16,
        wMilliseconds: 0,
    };
    let mut local_st = SYSTEMTIME::default();
    let ok = unsafe { SystemTimeToTzSpecificLocalTime(None, &utc_st, &mut local_st) };
    if ok.is_ok() {
        (
            local_st.wYear as i32,
            local_st.wMonth as u32,
            local_st.wDay as u32,
            local_st.wHour as u32,
            local_st.wMinute as u32,
            local_st.wSecond as u32,
        )
    } else {
        (y as i32, m, d, h, min, s)
    }
}

pub fn format_local_date(epoch_secs: u64) -> String {
    let (y, m, d, _, _, _) = decompose_local(epoch_secs);
    format!("{:04}-{:02}-{:02}", y, m, d)
}

pub fn local_hour(epoch_secs: u64) -> u32 {
    decompose_local(epoch_secs).3
}

pub fn local_minute_of_day(epoch_secs: u64) -> u32 {
    let (_, _, _, h, min, _) = decompose_local(epoch_secs);
    h * 60 + min
}

pub fn local_weekday_mon0(epoch_secs: u64) -> u8 {
    let (y, m, d, _, _, _) = decompose_local(epoch_secs);
    weekday_mon0(y, m, d) as u8
}

pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let mut y = y as i64;
    let m = m as i64;
    let d = d as i64;
    y -= if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

/// Returns Monday=0 .. Sunday=6.
pub fn weekday_mon0(y: i32, m: u32, d: u32) -> u32 {
    // 1970-01-01 was Thursday (index 3 in Mon=0..Sun=6)
    let days = days_from_civil(y, m, d);
    ((days + 3).rem_euclid(7)) as u32
}

/// Converts Unix epoch seconds to UTC `(year, month, day, hour, minute, second)`.
pub fn decompose_utc(epoch_secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (epoch_secs / 86_400) as i64;
    let rem = (epoch_secs % 86_400) as u32;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32, hour, min, sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_epoch_accurately() {
        assert_eq!(format_utc_ts(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc_ts(1_709_210_096), "2024-02-29T12:34:56Z");
    }
}
