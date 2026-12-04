//! How busy a process is, as the colour of its number: normal, warm or hot. Only the number changes colour (no cell
//! backgrounds, no bars), so the table stays calm and the hog still stands out. Thresholds are the spec's starting
//! points, to be tuned on real data.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heat {
    Normal,
    Warm,
    Hot,
}

fn level(value: f64, warm: f64, hot: f64) -> Heat {
    if value >= hot {
        Heat::Hot
    } else if value >= warm {
        Heat::Warm
    } else {
        Heat::Normal // also NaN
    }
}

/// `pct`: share of the whole machine, 0..=100.
pub fn cpu_heat(pct: f32) -> Heat {
    level(pct as f64, 5.0, 25.0)
}

/// Share of physical memory; with an unknown total nothing is hot.
pub fn mem_heat(bytes: u64, total: u64) -> Heat {
    if total == 0 {
        return Heat::Normal;
    }
    level(bytes as f64 / total as f64 * 100.0, 5.0, 15.0)
}

pub fn disk_heat(bytes_per_s: u64) -> Heat {
    level(bytes_per_s as f64, 1_048_576.0, 20.0 * 1_048_576.0)
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "used once per-process network traffic is collected"
    )
)]
pub fn net_heat(bits_per_s: u64) -> Heat {
    level(bits_per_s as f64, 1_000_000.0, 20_000_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu() {
        assert_eq!(cpu_heat(4.9), Heat::Normal);
        assert_eq!(cpu_heat(5.0), Heat::Warm);
        assert_eq!(cpu_heat(24.9), Heat::Warm);
        assert_eq!(cpu_heat(25.0), Heat::Hot);
        assert_eq!(cpu_heat(f32::NAN), Heat::Normal);
    }

    #[test]
    fn memory_is_share_of_ram() {
        let t: u64 = 20 << 30; // divides evenly, so t / 20 is exactly 5 %
        assert_eq!(mem_heat(t / 20 - 1, t), Heat::Normal);
        assert_eq!(mem_heat(t / 20, t), Heat::Warm);
        assert_eq!(mem_heat(t * 15 / 100, t), Heat::Hot);
        assert_eq!(mem_heat(1 << 30, 0), Heat::Normal);
    }

    #[test]
    fn disk() {
        assert_eq!(disk_heat(1_048_575), Heat::Normal);
        assert_eq!(disk_heat(1_048_576), Heat::Warm);
        assert_eq!(disk_heat(20 * 1_048_576), Heat::Hot);
    }

    #[test]
    fn network() {
        assert_eq!(net_heat(999_999), Heat::Normal);
        assert_eq!(net_heat(1_000_000), Heat::Warm);
        assert_eq!(net_heat(20_000_000), Heat::Hot);
    }
}
