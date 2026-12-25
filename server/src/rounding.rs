//! Rounds amounts for an answer, so that it is free of noise such as 0.30000000000000004 and of
//! negative zeros.

pub(crate) fn round1(x: f64) -> f64 {
    to(10.0, x)
}

pub(crate) fn round2(x: f64) -> f64 {
    to(100.0, x)
}

/// Rounds to four decimals, for amounts such as the Boost of one priority, which two decimals would
/// hide.
pub(crate) fn round4(x: f64) -> f64 {
    to(10_000.0, x)
}

fn to(parts: f64, x: f64) -> f64 {
    // Adding 0 turns -0 into 0.
    (x * parts).round() / parts + 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_rounds_to_zero_has_no_sign() {
        for round in [round1, round2, round4] {
            assert_eq!(serde_json::json!(round(-0.000_01)).to_string(), "0.0");
        }
        assert_eq!(
            (round1(-0.16), round2(1.006), round4(0.1 + 0.2)),
            (-0.2, 1.01, 0.3)
        );
    }
}
