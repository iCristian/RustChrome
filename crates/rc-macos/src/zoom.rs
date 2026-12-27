//! Page zoom steps, matching Chrome's between 50% and 300%.

const STEPS: &[f64] = &[
    0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
];

/// The next step from `current`, which may lie between two steps.
pub fn step(current: f64, larger: bool) -> f64 {
    const SLACK: f64 = 0.001;
    let next = if larger {
        STEPS.iter().find(|value| **value > current + SLACK)
    } else {
        STEPS.iter().rev().find(|value| **value < current - SLACK)
    };
    next.copied().unwrap_or_else(|| supported(current))
}

/// Clamp a stored value: `zoom.json` is shared and allows a wider range.
pub fn supported(value: f64) -> f64 {
    value.clamp(STEPS[0], STEPS[STEPS.len() - 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_up_and_down_and_stops_at_the_ends() {
        assert_eq!(step(1.0, true), 1.1);
        assert_eq!(step(1.0, false), 0.9);
        assert_eq!(step(3.0, true), 3.0);
        assert_eq!(step(0.5, false), 0.5);
    }

    #[test]
    fn values_from_other_shells_snap_to_the_nearest_step() {
        assert_eq!(step(1.05, true), 1.1);
        assert_eq!(step(1.05, false), 1.0);
        assert_eq!(step(5.0, true), 3.0);
        assert_eq!(supported(0.25), 0.5);
    }
}
