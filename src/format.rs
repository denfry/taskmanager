//! Number formatting for the UI (Russian decimal comma, binary units as Task Manager shows them).

const KB: f64 = 1024.0;
const MB: f64 = KB * 1024.0;
const GB: f64 = MB * 1024.0;

fn comma(s: String) -> String {
    s.replace('.', ",")
}

pub fn bytes(n: u64) -> String {
    let v = n as f64;
    if v >= GB {
        comma(format!("{:.2} ГБ", v / GB))
    } else if v >= MB {
        comma(format!("{:.1} МБ", v / MB))
    } else if v >= KB {
        format!("{:.0} КБ", v / KB)
    } else {
        format!("{n} Б")
    }
}

pub fn rate(bps: u64) -> String {
    if bps == 0 {
        return "0 МБ/с".into();
    }
    let v = bps as f64;
    if v >= MB {
        comma(format!("{:.1} МБ/с", v / MB))
    } else {
        comma(format!("{:.1} КБ/с", (v / KB).max(0.1)))
    }
}

pub fn percent(p: f32) -> String {
    comma(format!("{:.1} %", p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_pick_the_unit() {
        assert_eq!(bytes(0), "0 Б");
        assert_eq!(bytes(2048), "2 КБ");
        assert_eq!(bytes(5 * 1024 * 1024 + 512 * 1024), "5,5 МБ");
        assert_eq!(bytes(3 * 1024 * 1024 * 1024), "3,00 ГБ");
    }

    #[test]
    fn rates_never_round_activity_to_zero() {
        assert_eq!(rate(0), "0 МБ/с");
        assert_eq!(rate(10), "0,1 КБ/с");
        assert_eq!(rate(3 * 1024 * 1024), "3,0 МБ/с");
    }

    #[test]
    fn percent_uses_a_decimal_comma() {
        assert_eq!(percent(12.34), "12,3 %");
    }
}
