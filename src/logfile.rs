//! Logs go to stderr (terminal) and to bridge.log in the app data folder, so a release build on Windows
//! (no console) still leaves a trace. The file is restarted when it grows past 1 MB.
use std::{fs::OpenOptions, io::Write};

const MAX_BYTES: u64 = 1_000_000;

pub fn write(line: &str) {
    eprintln!("{line}");
    let path = bridge::files::app_data_dir().join("bridge.log");
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
    let too_big = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES);
    if let Ok(mut f) = OpenOptions::new().create(true).append(!too_big).write(true).truncate(too_big).open(&path) {
        let _ = writeln!(f, "{} {line}", chrono_free_time());
    }
}

/// "2026-12-23 10:15:02" in UTC, without a date crate.
fn chrono_free_time() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (days, secs) = (t / 86_400, t % 86_400);
    // civil-from-days (Howard Hinnant)
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}Z", secs / 3600, secs % 3600 / 60, secs % 60)
}

#[cfg(test)]
mod tests {
    #[test]
    fn timestamp_has_the_expected_shape() {
        let t = super::chrono_free_time();
        assert_eq!(t.len(), 20, "{t}");
        assert!(t.starts_with("20") && t.ends_with('Z'));
    }
}
