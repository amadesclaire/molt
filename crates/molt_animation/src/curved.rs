//! A curved view of a controller's value.

use crate::controller::AnimationController;
use crate::curve::Curve;
use crate::status::AnimationStatus;
use crate::tween::AnimationValue;

/// Applies a curve to a controller's value. Flutter's `CurvedAnimation`.
///
/// This holds no reference to the controller: pass it to
/// [`value`](Self::value) each time. `reverse_curve`, when set, is used while
/// the animation runs in reverse.
///
/// Flutter's `CurvedAnimation` also remembers the direction an animation
/// started in, so reversing mid-flight keeps the forward curve until the
/// animation stops (otherwise the value would jump). To get that behaviour,
/// feed every status change from [`TickResult`](crate::TickResult) into
/// [`handle_status`](Self::handle_status). Without it, the curve is picked from
/// the controller's current status alone.
#[derive(Debug)]
pub struct CurvedAnimation {
    /// The curve used going forward, and in reverse when `reverse_curve` is `None`.
    pub curve: Box<dyn Curve>,
    /// The curve used going in reverse.
    pub reverse_curve: Option<Box<dyn Curve>>,
    curve_direction: Option<AnimationStatus>,
}

impl CurvedAnimation {
    /// Applies `curve` in both directions.
    pub fn new(curve: impl Curve + 'static) -> Self {
        Self {
            curve: Box::new(curve),
            reverse_curve: None,
            curve_direction: None,
        }
    }

    /// Uses `reverse_curve` while the animation runs in reverse.
    pub fn with_reverse_curve(mut self, reverse_curve: impl Curve + 'static) -> Self {
        self.reverse_curve = Some(Box::new(reverse_curve));
        self
    }

    /// Records a status change of the controller. Flutter's `_updateCurveDirection`.
    ///
    /// The first running status after a stop fixes the curve until the
    /// animation is dismissed or completed again.
    pub fn handle_status(&mut self, status: AnimationStatus) {
        self.curve_direction = match status {
            AnimationStatus::Dismissed | AnimationStatus::Completed => None,
            AnimationStatus::Forward | AnimationStatus::Reverse => {
                Some(self.curve_direction.unwrap_or(status))
            }
        };
    }

    fn use_forward_curve(&self, parent: &AnimationController) -> bool {
        self.reverse_curve.is_none()
            || self.curve_direction.unwrap_or(parent.status()) != AnimationStatus::Reverse
    }

    /// The curved value of `parent`.
    pub fn value(&self, parent: &AnimationController) -> f64 {
        let t = parent.value();
        let curve = match &self.reverse_curve {
            Some(reverse) if !self.use_forward_curve(parent) => reverse,
            _ => &self.curve,
        };
        if t == 0.0 || t == 1.0 {
            return t;
        }
        curve.transform(t)
    }

    /// Pairs this curve with `parent`, giving something that can be passed to
    /// [`Animatable::evaluate`](crate::Animatable::evaluate).
    pub fn on<'a>(&'a self, parent: &'a AnimationController) -> CurvedValue<'a> {
        CurvedValue { curved: self, parent }
    }
}

/// A [`CurvedAnimation`] applied to a controller, made by [`CurvedAnimation::on`].
#[derive(Clone, Copy, Debug)]
pub struct CurvedValue<'a> {
    curved: &'a CurvedAnimation,
    parent: &'a AnimationController,
}

impl AnimationValue for CurvedValue<'_> {
    fn value(&self) -> f64 {
        self.curved.value(self.parent)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::curves;
    use crate::tween::{Animatable, Tween};

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn applies_curve() {
        let mut c = AnimationController::new(ms(100));
        let curved = CurvedAnimation::new(curves::EASE_IN);
        c.set_value(0.5);
        assert_eq!(curved.value(&c), curves::EASE_IN.transform(0.5));
        c.set_value(1.0);
        assert_eq!(curved.value(&c), 1.0);
        c.set_value(0.0);
        assert_eq!(curved.value(&c), 0.0);
    }

    #[test]
    fn reverse_curve_only_while_reversing() {
        let curved = CurvedAnimation::new(curves::EASE_IN).with_reverse_curve(curves::EASE_OUT);
        let mut c = AnimationController::new(ms(100));
        c.forward(None);
        c.tick(ms(0));
        c.tick(ms(50));
        assert_eq!(c.status(), AnimationStatus::Forward);
        assert_eq!(curved.value(&c), curves::EASE_IN.transform(0.5));

        c.reverse(None);
        c.tick(ms(1000));
        assert_eq!(c.status(), AnimationStatus::Reverse);
        assert_eq!(curved.value(&c), curves::EASE_OUT.transform(0.5));

        // Stopped mid-way after a reverse: the status stays Reverse.
        c.stop();
        assert_eq!(curved.value(&c), curves::EASE_OUT.transform(0.5));

        // A value set while the last direction was forward uses the forward curve.
        c.forward(None);
        c.stop();
        assert_eq!(curved.value(&c), curves::EASE_IN.transform(0.5));
    }

    #[test]
    fn handle_status_keeps_the_starting_curve() {
        let mut curved = CurvedAnimation::new(curves::EASE_IN).with_reverse_curve(curves::EASE_OUT);
        let mut c = AnimationController::new(ms(100));
        curved.handle_status(AnimationStatus::Dismissed);
        let r = c.forward(None);
        curved.handle_status(r.status_changed.unwrap());
        c.tick(ms(0));
        c.tick(ms(50));
        // Reversing mid-flight keeps the forward curve.
        let r = c.reverse(None);
        curved.handle_status(r.status_changed.unwrap());
        assert_eq!(curved.value(&c), curves::EASE_IN.transform(0.5));
        // Once dismissed, the next reverse run uses the reverse curve.
        c.tick(ms(500));
        let r = c.tick(ms(600));
        curved.handle_status(r.status_changed.unwrap());
        assert!(c.is_dismissed());
        c.set_value(1.0);
        curved.handle_status(AnimationStatus::Completed);
        let r = c.reverse(None);
        curved.handle_status(r.status_changed.unwrap());
        c.tick(ms(0));
        c.tick(ms(50));
        assert_eq!(curved.value(&c), curves::EASE_OUT.transform(0.5));
    }

    #[test]
    fn evaluate_through_curved_value() {
        let curved = CurvedAnimation::new(curves::EASE_IN_OUT);
        let mut c = AnimationController::new(ms(100));
        c.set_value(0.5);
        let tween = Tween::new(0.0, 10.0);
        assert_eq!(tween.evaluate(&curved.on(&c)), 5.0);
    }
}
