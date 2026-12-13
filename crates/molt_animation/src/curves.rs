//! Preset curves, matching the constants on Flutter's `Curves` class.
//!
//! Names are Flutter's in upper snake case: `Curves.easeInOut` is
//! [`EASE_IN_OUT`], `Curves.fastOutSlowIn` is [`FAST_OUT_SLOW_IN`].

// The control points are copied digit for digit from Flutter's `curves.dart`.
// Grouping their digits would make them harder to compare with the source.
#![allow(clippy::unreadable_literal)]

use molt_core::Offset;

use crate::curve::{
    BounceInCurve, BounceInOutCurve, BounceOutCurve, Cubic, DecelerateCurve, ElasticInCurve,
    ElasticInOutCurve, ElasticOutCurve, Linear, ThreePointCubic,
};

/// The identity curve.
pub const LINEAR: Linear = Linear;
/// Starts fast and slows down: `1 - (1 - t)^2`.
pub const DECELERATE: DecelerateCurve = DecelerateCurve;
/// Speeds up quickly and ends slowly. CSS `ease`.
pub const EASE: Cubic = Cubic::new(0.25, 0.1, 0.25, 1.0);
/// Starts slowly and ends at full speed. CSS `ease-in`.
pub const EASE_IN: Cubic = Cubic::new(0.42, 0.0, 1.0, 1.0);
/// Starts slowly and ends linearly.
pub const EASE_IN_TO_LINEAR: Cubic = Cubic::new(0.67, 0.03, 0.65, 0.09);
/// Ease in, sine shaped.
pub const EASE_IN_SINE: Cubic = Cubic::new(0.47, 0.0, 0.745, 0.715);
/// Ease in, quadratic.
pub const EASE_IN_QUAD: Cubic = Cubic::new(0.55, 0.085, 0.68, 0.53);
/// Ease in, cubic.
pub const EASE_IN_CUBIC: Cubic = Cubic::new(0.55, 0.055, 0.675, 0.19);
/// Ease in, quartic.
pub const EASE_IN_QUART: Cubic = Cubic::new(0.895, 0.03, 0.685, 0.22);
/// Ease in, quintic.
pub const EASE_IN_QUINT: Cubic = Cubic::new(0.755, 0.05, 0.855, 0.06);
/// Ease in, exponential.
pub const EASE_IN_EXPO: Cubic = Cubic::new(0.95, 0.05, 0.795, 0.035);
/// Ease in, circular.
pub const EASE_IN_CIRC: Cubic = Cubic::new(0.6, 0.04, 0.98, 0.335);
/// Ease in that dips below zero before rising.
pub const EASE_IN_BACK: Cubic = Cubic::new(0.6, -0.28, 0.735, 0.045);
/// Starts at full speed and ends slowly. CSS `ease-out`.
pub const EASE_OUT: Cubic = Cubic::new(0.0, 0.0, 0.58, 1.0);
/// Starts linearly and ends slowly.
pub const LINEAR_TO_EASE_OUT: Cubic = Cubic::new(0.35, 0.91, 0.33, 0.97);
/// Ease out, sine shaped.
pub const EASE_OUT_SINE: Cubic = Cubic::new(0.39, 0.575, 0.565, 1.0);
/// Ease out, quadratic.
pub const EASE_OUT_QUAD: Cubic = Cubic::new(0.25, 0.46, 0.45, 0.94);
/// Ease out, cubic.
pub const EASE_OUT_CUBIC: Cubic = Cubic::new(0.215, 0.61, 0.355, 1.0);
/// Ease out, quartic.
pub const EASE_OUT_QUART: Cubic = Cubic::new(0.165, 0.84, 0.44, 1.0);
/// Ease out, quintic.
pub const EASE_OUT_QUINT: Cubic = Cubic::new(0.23, 1.0, 0.32, 1.0);
/// Ease out, exponential.
pub const EASE_OUT_EXPO: Cubic = Cubic::new(0.19, 1.0, 0.22, 1.0);
/// Ease out, circular.
pub const EASE_OUT_CIRC: Cubic = Cubic::new(0.075, 0.82, 0.165, 1.0);
/// Ease out that overshoots above one before settling.
pub const EASE_OUT_BACK: Cubic = Cubic::new(0.175, 0.885, 0.32, 1.275);
/// Starts slowly, speeds up, and ends slowly. CSS `ease-in-out`.
pub const EASE_IN_OUT: Cubic = Cubic::new(0.42, 0.0, 0.58, 1.0);
/// Ease in and out, sine shaped.
pub const EASE_IN_OUT_SINE: Cubic = Cubic::new(0.445, 0.05, 0.55, 0.95);
/// Ease in and out, quadratic.
pub const EASE_IN_OUT_QUAD: Cubic = Cubic::new(0.455, 0.03, 0.515, 0.955);
/// Ease in and out, cubic.
pub const EASE_IN_OUT_CUBIC: Cubic = Cubic::new(0.645, 0.045, 0.355, 1.0);
/// Ease in and out with an emphasized, fast start. Material 3's standard emphasized easing.
pub const EASE_IN_OUT_CUBIC_EMPHASIZED: ThreePointCubic = ThreePointCubic::new(
    Offset::new(0.05, 0.0),
    Offset::new(0.133333, 0.06),
    Offset::new(0.166666, 0.4),
    Offset::new(0.208333, 0.82),
    Offset::new(0.25, 1.0),
);
/// Ease in and out, quartic.
pub const EASE_IN_OUT_QUART: Cubic = Cubic::new(0.77, 0.0, 0.175, 1.0);
/// Ease in and out, quintic.
pub const EASE_IN_OUT_QUINT: Cubic = Cubic::new(0.86, 0.0, 0.07, 1.0);
/// Ease in and out, exponential.
pub const EASE_IN_OUT_EXPO: Cubic = Cubic::new(1.0, 0.0, 0.0, 1.0);
/// Ease in and out, circular.
pub const EASE_IN_OUT_CIRC: Cubic = Cubic::new(0.785, 0.135, 0.15, 0.86);
/// Ease in and out that undershoots at the start and overshoots at the end.
pub const EASE_IN_OUT_BACK: Cubic = Cubic::new(0.68, -0.55, 0.265, 1.55);
/// Material's standard curve: starts quickly and eases into its final position.
pub const FAST_OUT_SLOW_IN: Cubic = Cubic::new(0.4, 0.0, 0.2, 1.0);
/// Fast at both ends and slow in the middle.
pub const SLOW_MIDDLE: Cubic = Cubic::new(0.15, 0.85, 0.85, 0.15);
/// Starts very fast and eases slowly to the end.
pub const FAST_LINEAR_TO_SLOW_EASE_IN: Cubic = Cubic::new(0.18, 1.0, 0.04, 1.0);
/// Speeds up quickly and then slows down gradually.
pub const FAST_EASE_IN_TO_SLOW_EASE_OUT: ThreePointCubic = ThreePointCubic::new(
    Offset::new(0.056, 0.024),
    Offset::new(0.108, 0.3085),
    Offset::new(0.198, 0.541),
    Offset::new(0.3655, 1.0),
    Offset::new(0.5465, 0.989),
);
/// Bounces in, growing in magnitude.
pub const BOUNCE_IN: BounceInCurve = BounceInCurve;
/// Bounces out, shrinking in magnitude.
pub const BOUNCE_OUT: BounceOutCurve = BounceOutCurve;
/// Bounces in, then out.
pub const BOUNCE_IN_OUT: BounceInOutCurve = BounceInOutCurve;
/// Elastic oscillation growing in magnitude, period 0.4.
pub const ELASTIC_IN: ElasticInCurve = ElasticInCurve::new(0.4);
/// Elastic oscillation shrinking in magnitude, period 0.4.
pub const ELASTIC_OUT: ElasticOutCurve = ElasticOutCurve::new(0.4);
/// Elastic oscillation growing then shrinking, period 0.4.
pub const ELASTIC_IN_OUT: ElasticInOutCurve = ElasticInOutCurve::new(0.4);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::Curve;

    fn close(a: f64, b: f64, eps: f64) -> bool {
        (a - b).abs() <= eps
    }

    fn all_curves() -> Vec<(&'static str, &'static dyn Curve)> {
        vec![
            ("linear", &LINEAR),
            ("decelerate", &DECELERATE),
            ("ease", &EASE),
            ("easeIn", &EASE_IN),
            ("easeInToLinear", &EASE_IN_TO_LINEAR),
            ("easeInSine", &EASE_IN_SINE),
            ("easeInQuad", &EASE_IN_QUAD),
            ("easeInCubic", &EASE_IN_CUBIC),
            ("easeInQuart", &EASE_IN_QUART),
            ("easeInQuint", &EASE_IN_QUINT),
            ("easeInExpo", &EASE_IN_EXPO),
            ("easeInCirc", &EASE_IN_CIRC),
            ("easeInBack", &EASE_IN_BACK),
            ("easeOut", &EASE_OUT),
            ("linearToEaseOut", &LINEAR_TO_EASE_OUT),
            ("easeOutSine", &EASE_OUT_SINE),
            ("easeOutQuad", &EASE_OUT_QUAD),
            ("easeOutCubic", &EASE_OUT_CUBIC),
            ("easeOutQuart", &EASE_OUT_QUART),
            ("easeOutQuint", &EASE_OUT_QUINT),
            ("easeOutExpo", &EASE_OUT_EXPO),
            ("easeOutCirc", &EASE_OUT_CIRC),
            ("easeOutBack", &EASE_OUT_BACK),
            ("easeInOut", &EASE_IN_OUT),
            ("easeInOutSine", &EASE_IN_OUT_SINE),
            ("easeInOutQuad", &EASE_IN_OUT_QUAD),
            ("easeInOutCubic", &EASE_IN_OUT_CUBIC),
            ("easeInOutCubicEmphasized", &EASE_IN_OUT_CUBIC_EMPHASIZED),
            ("easeInOutQuart", &EASE_IN_OUT_QUART),
            ("easeInOutQuint", &EASE_IN_OUT_QUINT),
            ("easeInOutExpo", &EASE_IN_OUT_EXPO),
            ("easeInOutCirc", &EASE_IN_OUT_CIRC),
            ("easeInOutBack", &EASE_IN_OUT_BACK),
            ("fastOutSlowIn", &FAST_OUT_SLOW_IN),
            ("slowMiddle", &SLOW_MIDDLE),
            ("fastLinearToSlowEaseIn", &FAST_LINEAR_TO_SLOW_EASE_IN),
            ("fastEaseInToSlowEaseOut", &FAST_EASE_IN_TO_SLOW_EASE_OUT),
            ("bounceIn", &BOUNCE_IN),
            ("bounceOut", &BOUNCE_OUT),
            ("bounceInOut", &BOUNCE_IN_OUT),
            ("elasticIn", &ELASTIC_IN),
            ("elasticOut", &ELASTIC_OUT),
            ("elasticInOut", &ELASTIC_IN_OUT),
        ]
    }

    #[test]
    fn every_curve_has_exact_endpoints() {
        for (name, c) in all_curves() {
            assert_eq!(c.transform(0.0), 0.0, "{name} at 0");
            assert_eq!(c.transform(1.0), 1.0, "{name} at 1");
            assert_eq!(c.transform(-0.5), 0.0, "{name} below 0");
            assert_eq!(c.transform(1.5), 1.0, "{name} above 1");
            for i in 1..100 {
                let v = c.transform(f64::from(i) / 100.0);
                assert!(v.is_finite(), "{name} not finite");
            }
        }
    }

    #[test]
    fn monotonic_curves_are_monotonic() {
        // Curves whose control points all lie in the unit square never go back.
        // The solver stops within 0.001 of the requested x, so allow that much
        // slack scaled by the steepest slope (about 10 for the expo presets).
        let overshooting = [
            "easeInBack",
            "easeOutBack",
            "easeInOutBack",
            "bounceIn",
            "bounceOut",
            "bounceInOut",
            "elasticIn",
            "elasticOut",
            "elasticInOut",
            // Ends at 0.989 before climbing back to 1, so it dips by design.
            "fastEaseInToSlowEaseOut",
        ];
        for (name, c) in all_curves() {
            if overshooting.contains(&name) {
                continue;
            }
            let values: Vec<f64> = (0..=1000)
                .map(|i| c.transform(f64::from(i) / 1000.0))
                .collect();
            for w in values.windows(2) {
                assert!(w[1] >= w[0] - 2e-2, "{name} went back: {w:?}");
            }
            assert!(
                values.iter().all(|v| (-1e-9..=1.0 + 1e-9).contains(v)),
                "{name} left the unit range"
            );
        }
    }

    #[test]
    fn overshooting_curves_overshoot() {
        let below = |c: &dyn Curve| (1..100).any(|i| c.transform(f64::from(i) / 100.0) < 0.0);
        let above = |c: &dyn Curve| (1..100).any(|i| c.transform(f64::from(i) / 100.0) > 1.0);
        assert!(below(&EASE_IN_BACK));
        assert!(above(&EASE_OUT_BACK));
        assert!(below(&EASE_IN_OUT_BACK) && above(&EASE_IN_OUT_BACK));
        assert!(below(&ELASTIC_IN));
        assert!(above(&ELASTIC_OUT));
        assert!(below(&ELASTIC_IN_OUT) && above(&ELASTIC_IN_OUT));
    }

    #[test]
    fn known_mid_values() {
        // Flutter's own documentation and tests use these.
        assert!(close(EASE.transform(0.5), 0.8024, 1e-3));
        assert_eq!(EASE_IN_OUT.transform(0.5), 0.5);
        assert!(close(EASE_IN_OUT_SINE.transform(0.5), 0.5, 1e-2));
        assert!(close(FAST_OUT_SLOW_IN.transform(0.5), 0.7746, 2e-3));
        assert!(close(SLOW_MIDDLE.transform(0.5), 0.5, 1e-3));
        assert_eq!(LINEAR.transform(0.37), 0.37);
        assert!(close(DECELERATE.transform(0.25), 0.4375, 1e-12));
        assert!(close(BOUNCE_OUT.transform(0.5), 0.765_625, 1e-12));
        assert!(close(BOUNCE_IN.transform(0.5), 0.234_375, 1e-12));
    }

    #[test]
    fn ease_in_and_ease_out_are_mirror_images() {
        // easeIn = cubic(0.42, 0, 1, 1); its flip is cubic(0, 0, 0.58, 1) = easeOut.
        let flipped = EASE_IN.flipped();
        for i in 1..50 {
            let t = f64::from(i) / 50.0;
            assert!(close(flipped.transform(t), EASE_OUT.transform(t), 1e-2));
        }
    }

    #[test]
    fn fast_ease_in_to_slow_ease_out_hits_its_midpoint() {
        assert!(close(
            FAST_EASE_IN_TO_SLOW_EASE_OUT.transform(0.198),
            0.541,
            1e-9
        ));
    }
}
