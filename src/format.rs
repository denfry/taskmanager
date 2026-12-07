//! Number formatting for the UI: binary units as Task Manager shows them, and the language's decimal separator.

use crate::{i18n, text};

const KB: f64 = 1024.0;
const MB: f64 = KB * 1024.0;
const GB: f64 = MB * 1024.0;

fn comma(s: String) -> String {
    if i18n::decimal_comma() { s.replace('.', ",") } else { s }
}

pub fn bytes(n: u64) -> String {
    let v = n as f64;
    if v >= GB {
        comma(format!("{:.2} {}", v / GB, text::unit_gb()))
    } else if v >= MB {
        comma(format!("{:.1} {}", v / MB, text::unit_mb()))
    } else if v >= KB {
        format!("{:.0} {}", v / KB, text::unit_kb())
    } else {
        format!("{n} {}", text::unit_b())
    }
}

pub fn rate(bps: u64) -> String {
    if bps == 0 {
        return format!("0 {}{}", text::unit_mb(), text::per_second());
    }
    let v = bps as f64;
    if v >= MB {
        comma(format!(
            "{:.1} {}{}",
            v / MB,
            text::unit_mb(),
            text::per_second()
        ))
    } else {
        comma(format!(
            "{:.1} {}{}",
            (v / KB).max(0.1),
            text::unit_kb(),
            text::per_second()
        ))
    }
}

/// Memory as the Performance page heads it: "9,2 / 13,9 ГБ".
pub fn used_of_total(used: u64, total: u64) -> String {
    comma(format!(
        "{:.1} / {:.1} {}",
        used as f64 / GB,
        total as f64 / GB,
        text::unit_gb()
    ))
}

/// "12.3%" in English; languages that write a decimal comma also put a space before the sign ("12,3 %").
pub fn percent(p: f32) -> String {
    if i18n::decimal_comma() { comma(format!("{:.1} %", p)) } else { format!("{:.1}%", p) }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Tests never call i18n::init, so they see English.

    #[test]
    fn bytes_pick_the_unit() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(2048), "2 KB");
        assert_eq!(bytes(5 * 1024 * 1024 + 512 * 1024), "5.5 MB");
        assert_eq!(bytes(3 * 1024 * 1024 * 1024), "3.00 GB");
    }

    #[test]
    fn rates_never_round_activity_to_zero() {
        assert_eq!(rate(0), "0 MB/s");
        assert_eq!(rate(10), "0.1 KB/s");
        assert_eq!(rate(3 * 1024 * 1024), "3.0 MB/s");
    }

    #[test]
    fn used_of_total_in_gigabytes() {
        let gb = 1024 * 1024 * 1024;
        assert_eq!(used_of_total(9 * gb + gb / 5, 14 * gb - gb / 10), "9.2 / 13.9 GB");
        assert_eq!(used_of_total(0, 0), "0.0 / 0.0 GB");
    }

    #[test]
    fn percent_in_english() {
        assert_eq!(percent(12.34), "12.3%");
    }
}
