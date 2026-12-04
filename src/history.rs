//! The last minute of a metric, one point per collector pass, kept on the UI side so a chart never recomputes it.

use std::collections::VecDeque;

/// One minute at one snapshot a second.
pub const POINTS: usize = 60;

/// Rate charts never scale below these, so an idle disk or network is a flat line at the bottom, not magnified noise.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "used once disk and network totals are collected")
)]
pub const DISK_FLOOR: f64 = 1_048_576.0; // 1 MB/s, in bytes per second
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "used once disk and network totals are collected")
)]
pub const NET_FLOOR: f64 = 1_000_000.0; // 1 Mbit/s, in bits per second

#[derive(Clone, Debug, Default)]
pub struct History {
    points: VecDeque<f32>,
}

impl History {
    pub fn new() -> Self {
        Self {
            points: VecDeque::with_capacity(POINTS),
        }
    }

    pub fn push(&mut self, v: f32) {
        if self.points.len() == POINTS {
            self.points.pop_front();
        }
        self.points.push_back(v);
    }

    /// Oldest first.
    pub fn iter(&self) -> impl Iterator<Item = f32> + '_ {
        self.points.iter().copied()
    }

    pub fn last(&self) -> Option<f32> {
        self.points.back().copied()
    }

    /// 0 when empty.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "used once disk and network totals are collected")
    )]
    pub fn max(&self) -> f32 {
        self.iter().fold(0.0, f32::max)
    }
}

/// The top of a rate chart: the smallest 1, 2 or 5 × 10ⁿ at or above `max`, never below `floor`. A fixed set of steps
/// keeps the scale from jumping with every small change in traffic.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "used once disk and network totals are collected")
)]
pub fn nice_ceiling(max: f64, floor: f64) -> f64 {
    if !max.is_finite() || max <= floor {
        return floor;
    }
    let base = 10f64.powi(max.log10().floor() as i32);
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * base)
        .find(|&v| v >= max)
        .unwrap_or(10.0 * base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_sixty_oldest_first() {
        let mut h = History::new();
        for i in 0..70 {
            h.push(i as f32);
        }
        assert_eq!(h.iter().count(), 60);
        assert_eq!(h.iter().next(), Some(10.0));
        assert_eq!(h.iter().last(), Some(69.0));
        assert_eq!(h.last(), Some(69.0));
        assert_eq!(h.max(), 69.0);
    }

    #[test]
    fn a_short_history_has_only_its_points() {
        let mut h = History::new();
        h.push(3.0);
        h.push(1.0);
        assert_eq!(h.iter().collect::<Vec<_>>(), vec![3.0, 1.0]);
        assert_eq!(h.max(), 3.0);
    }

    #[test]
    fn empty_history_has_no_points() {
        assert_eq!(History::new().iter().count(), 0);
        assert_eq!(History::new().max(), 0.0);
        assert_eq!(History::new().last(), None);
    }

    #[test]
    fn nice_steps() {
        assert_eq!(nice_ceiling(3.2e6, 1e6), 5e6);
        assert_eq!(nice_ceiling(5e6, 1e6), 5e6);
        assert_eq!(nice_ceiling(5.1e6, 1e6), 1e7);
        assert_eq!(nice_ceiling(1.1e7, 1e6), 2e7);
        assert_eq!(nice_ceiling(1.5e8, 1e6), 2e8);
    }

    #[test]
    fn all_zero_uses_the_floor() {
        assert_eq!(nice_ceiling(0.0, DISK_FLOOR), DISK_FLOOR);
        assert_eq!(nice_ceiling(f64::NAN, NET_FLOOR), NET_FLOOR);
        assert_eq!(nice_ceiling(-5.0, NET_FLOOR), NET_FLOOR);
        assert_eq!(nice_ceiling(f64::INFINITY, NET_FLOOR), NET_FLOOR);
    }
}
