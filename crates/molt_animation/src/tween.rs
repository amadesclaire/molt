//! Tweens: mappings from an animation's `f64` value to values of other types.

use std::fmt;

use crate::curve::Curve;
use crate::lerp::Lerp;

/// Anything that has a current `f64` animation value: a controller, a curved
/// view of one, or a plain number.
///
/// This stands in for Flutter's `Animation<double>` as the argument to
/// [`Animatable::evaluate`].
pub trait AnimationValue {
    /// The current value, usually in `0.0..=1.0`.
    fn value(&self) -> f64;
}

impl AnimationValue for f64 {
    fn value(&self) -> f64 {
        *self
    }
}

impl<A: AnimationValue + ?Sized> AnimationValue for &A {
    fn value(&self) -> f64 {
        (**self).value()
    }
}

/// A mapping from an `f64` (usually an animation value in `0.0..=1.0`) to a `T`.
///
/// Flutter's `Animatable<T>`. The trait is object safe; the combinators have a
/// `Self: Sized` bound.
pub trait Animatable<T> {
    /// The value for `t`.
    fn transform(&self, t: f64) -> T;

    /// The value for an animation's current value.
    fn evaluate(&self, animation: &dyn AnimationValue) -> T {
        self.transform(animation.value())
    }

    /// Feeds `t` through `parent` first, then through `self`.
    ///
    /// Flutter's `Animatable.chain`. `tween.chain(CurveTween::new(EASE))` applies
    /// the curve before the tween.
    fn chain<P: Animatable<f64>>(self, parent: P) -> Chained<P, Self>
    where
        Self: Sized,
    {
        Chained { parent, child: self }
    }

    /// Shorthand for `self.chain(CurveTween::new(curve))`.
    fn curved<C: Curve>(self, curve: C) -> Chained<CurveTween<C>, Self>
    where
        Self: Sized,
    {
        self.chain(CurveTween::new(curve))
    }
}

impl<T, A: Animatable<T> + ?Sized> Animatable<T> for Box<A> {
    fn transform(&self, t: f64) -> T {
        (**self).transform(t)
    }
}

impl<T, A: Animatable<T> + ?Sized> Animatable<T> for &A {
    fn transform(&self, t: f64) -> T {
        (**self).transform(t)
    }
}

/// Linear interpolation from `begin` to `end`. Flutter's `Tween<T>`.
///
/// `transform(0.0)` returns `begin` and `transform(1.0)` returns `end` exactly;
/// other values of `t` (including ones outside `0.0..=1.0`) use [`Lerp`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween<T> {
    /// The value at `t = 0`.
    pub begin: T,
    /// The value at `t = 1`.
    pub end: T,
}

impl<T: Lerp + Clone> Tween<T> {
    /// Creates a tween.
    pub const fn new(begin: T, end: T) -> Self {
        Self { begin, end }
    }

    /// The interpolated value at `t`, without the exact-endpoint rule.
    pub fn lerp(&self, t: f64) -> T {
        T::lerp(&self.begin, &self.end, t)
    }
}

impl<T: Lerp + Clone> Animatable<T> for Tween<T> {
    fn transform(&self, t: f64) -> T {
        if t == 0.0 {
            return self.begin.clone();
        }
        if t == 1.0 {
            return self.end.clone();
        }
        self.lerp(t)
    }
}

/// The reverse of another animatable: `parent.transform(1 - t)`.
///
/// Flutter's `ReverseTween`, generalized to any animatable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverseTween<A> {
    /// The animatable being reversed.
    pub parent: A,
}

impl<A> ReverseTween<A> {
    /// Reverses `parent`.
    pub const fn new(parent: A) -> Self {
        Self { parent }
    }
}

impl<T, A: Animatable<T>> Animatable<T> for ReverseTween<A> {
    fn transform(&self, t: f64) -> T {
        self.parent.transform(1.0 - t)
    }
}

/// A tween that always returns the same value. Flutter's `ConstantTween`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConstantTween<T> {
    /// The value returned for every `t`.
    pub value: T,
}

impl<T: Clone> ConstantTween<T> {
    /// Creates a constant tween.
    pub const fn new(value: T) -> Self {
        Self { value }
    }
}

impl<T: Clone> Animatable<T> for ConstantTween<T> {
    fn transform(&self, _t: f64) -> T {
        self.value.clone()
    }
}

/// Converts an interpolated float to an integer. The value is finite and rounded
/// or floored, so truncation only happens past `i64`'s range, where `as` saturates.
#[allow(clippy::cast_possible_truncation)]
fn to_i64(v: f64) -> i64 {
    v as i64
}

/// Integer interpolation that rounds to the nearest integer. Flutter's `IntTween`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntTween {
    /// The value at `t = 0`.
    pub begin: i64,
    /// The value at `t = 1`.
    pub end: i64,
}

impl IntTween {
    /// Creates the tween.
    pub const fn new(begin: i64, end: i64) -> Self {
        Self { begin, end }
    }
}

// i64 to f64 loses precision past 2^53, far beyond any animated integer.
#[allow(clippy::cast_precision_loss)]
fn int_lerp(begin: i64, end: i64, t: f64) -> f64 {
    begin as f64 + (end as f64 - begin as f64) * t
}

impl Animatable<i64> for IntTween {
    fn transform(&self, t: f64) -> i64 {
        if t == 0.0 {
            return self.begin;
        }
        if t == 1.0 {
            return self.end;
        }
        to_i64(int_lerp(self.begin, self.end, t).round())
    }
}

/// Integer interpolation that floors (rounds toward negative infinity).
/// Flutter's `StepTween`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepTween {
    /// The value at `t = 0`.
    pub begin: i64,
    /// The value at `t = 1`.
    pub end: i64,
}

impl StepTween {
    /// Creates the tween.
    pub const fn new(begin: i64, end: i64) -> Self {
        Self { begin, end }
    }
}

impl Animatable<i64> for StepTween {
    fn transform(&self, t: f64) -> i64 {
        if t == 0.0 {
            return self.begin;
        }
        if t == 1.0 {
            return self.end;
        }
        to_i64(int_lerp(self.begin, self.end, t).floor())
    }
}

/// Maps `t` through a curve. Flutter's `CurveTween`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveTween<C> {
    /// The curve applied to `t`.
    pub curve: C,
}

impl<C: Curve> CurveTween<C> {
    /// Creates the tween.
    pub const fn new(curve: C) -> Self {
        Self { curve }
    }
}

impl<C: Curve> Animatable<f64> for CurveTween<C> {
    fn transform(&self, t: f64) -> f64 {
        self.curve.transform(t)
    }
}

/// Two animatables run in sequence: `child.transform(parent.transform(t))`.
/// Built by [`Animatable::chain`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chained<P, A> {
    /// Applied first, to the raw `t`.
    pub parent: P,
    /// Applied to the parent's output.
    pub child: A,
}

impl<T, P: Animatable<f64>, A: Animatable<T>> Animatable<T> for Chained<P, A> {
    fn transform(&self, t: f64) -> T {
        self.child.transform(self.parent.transform(t))
    }
}

/// Why a [`TweenSequence`] could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TweenSequenceError {
    /// The sequence has no items.
    Empty,
    /// An item has a negative or non-finite weight.
    InvalidWeight,
    /// The weights add up to zero.
    ZeroTotalWeight,
}

impl fmt::Display for TweenSequenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("a tween sequence needs at least one item"),
            Self::InvalidWeight => f.write_str("tween sequence weights must be finite and non-negative"),
            Self::ZeroTotalWeight => f.write_str("tween sequence weights add up to zero"),
        }
    }
}

impl std::error::Error for TweenSequenceError {}

/// One item of a [`TweenSequence`]. Flutter's `TweenSequenceItem`.
pub struct TweenSequenceItem<T> {
    /// The animatable used during this item's share of the timeline.
    pub tween: Box<dyn Animatable<T>>,
    /// This item's share of the timeline, relative to the other items.
    pub weight: f64,
}

impl<T> TweenSequenceItem<T> {
    /// Creates an item.
    pub fn new(tween: impl Animatable<T> + 'static, weight: f64) -> Self {
        Self {
            tween: Box::new(tween),
            weight,
        }
    }
}

impl<T> fmt::Debug for TweenSequenceItem<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TweenSequenceItem")
            .field("weight", &self.weight)
            .finish_non_exhaustive()
    }
}

/// Several animatables played one after another, each over a share of the unit
/// interval proportional to its weight. Flutter's `TweenSequence`.
pub struct TweenSequence<T> {
    items: Vec<TweenSequenceItem<T>>,
    /// `(start, end)` of each item, in `0.0..=1.0`. The last one ends at exactly 1.
    intervals: Vec<(f64, f64)>,
}

impl<T> fmt::Debug for TweenSequence<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TweenSequence")
            .field("items", &self.items)
            .field("intervals", &self.intervals)
            .finish()
    }
}

impl<T> TweenSequence<T> {
    /// Builds a sequence from its items.
    ///
    /// # Errors
    ///
    /// Fails when `items` is empty, a weight is negative or not finite, or the
    /// weights add up to zero.
    pub fn new(items: Vec<TweenSequenceItem<T>>) -> Result<Self, TweenSequenceError> {
        if items.is_empty() {
            return Err(TweenSequenceError::Empty);
        }
        if items.iter().any(|i| !i.weight.is_finite() || i.weight < 0.0) {
            return Err(TweenSequenceError::InvalidWeight);
        }
        let total: f64 = items.iter().map(|i| i.weight).sum();
        if total <= 0.0 {
            return Err(TweenSequenceError::ZeroTotalWeight);
        }
        let mut intervals = Vec::with_capacity(items.len());
        let mut start = 0.0;
        for (index, item) in items.iter().enumerate() {
            let end = if index == items.len() - 1 {
                1.0
            } else {
                start + item.weight / total
            };
            intervals.push((start, end));
            start = end;
        }
        Ok(Self { items, intervals })
    }

    /// The `(start, end)` span of each item on the unit interval.
    pub fn intervals(&self) -> &[(f64, f64)] {
        &self.intervals
    }

    fn evaluate_at(&self, t: f64, index: usize) -> T {
        let (start, end) = self.intervals[index];
        let local = if end > start {
            (t - start) / (end - start)
        } else {
            1.0
        };
        self.items[index].tween.transform(local)
    }
}

impl<T> Animatable<T> for TweenSequence<T> {
    /// `t` is clamped to `0.0..=1.0`. Each item covers `start <= t < end`, and
    /// `t = 1.0` belongs to the last item, as in Flutter.
    fn transform(&self, t: f64) -> T {
        let last = self.items.len() - 1;
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        if t == 1.0 {
            return self.evaluate_at(t, last);
        }
        let index = self
            .intervals
            .iter()
            .position(|&(start, end)| t >= start && t < end)
            .unwrap_or(last);
        self.evaluate_at(t, index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves;
    use molt_core::{Color, Offset};

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn tween_endpoints_exact_and_extrapolates() {
        let t = Tween::new(10.0, 20.0);
        assert_eq!(t.transform(0.0), 10.0);
        assert_eq!(t.transform(1.0), 20.0);
        assert!(close(t.transform(0.5), 15.0));
        assert!(close(t.transform(1.5), 25.0));
        assert!(close(t.transform(-0.5), 5.0));
    }

    #[test]
    fn tween_of_geometry_and_color() {
        let t = Tween::new(Offset::new(0.0, 0.0), Offset::new(10.0, 20.0));
        assert_eq!(t.transform(0.5), Offset::new(5.0, 10.0));
        let c = Tween::new(Color::BLACK, Color::WHITE);
        assert_eq!(c.transform(0.5).to_rgba8(), [128, 128, 128, 255]);
    }

    #[test]
    fn evaluate_reads_animation_value() {
        let t = Tween::new(0.0, 100.0);
        assert!(close(t.evaluate(&0.25), 25.0));
    }

    #[test]
    fn chain_applies_curve_first() {
        let t = Tween::new(0.0, 100.0).chain(CurveTween::new(curves::EASE_IN_OUT));
        assert_eq!(t.transform(0.5), 50.0);
        assert_eq!(t.transform(0.0), 0.0);
        assert_eq!(t.transform(1.0), 100.0);
        let expected = 100.0 * curves::EASE_IN.transform(0.3);
        let curved = Tween::new(0.0, 100.0).curved(curves::EASE_IN);
        assert!(close(curved.transform(0.3), expected));
        assert!(curved.transform(0.3) < 30.0);
    }

    #[test]
    fn chain_tween_into_tween() {
        // An inner tween over f64 can remap t, as in Flutter.
        let t = Tween::new(0.0, 10.0).chain(Tween::new(0.5, 1.0));
        assert_eq!(t.transform(0.0), 5.0);
        assert_eq!(t.transform(1.0), 10.0);
    }

    #[test]
    fn reverse_and_constant() {
        let r = ReverseTween::new(Tween::new(0.0, 10.0));
        assert_eq!(r.transform(0.0), 10.0);
        assert_eq!(r.transform(1.0), 0.0);
        assert!(close(r.transform(0.25), 7.5));
        let c = ConstantTween::new(3.5);
        assert_eq!(c.transform(0.0), 3.5);
        assert_eq!(c.transform(0.7), 3.5);
    }

    #[test]
    fn int_tween_rounds() {
        let t = IntTween::new(0, 10);
        assert_eq!(t.transform(0.0), 0);
        assert_eq!(t.transform(0.14), 1);
        assert_eq!(t.transform(0.16), 2);
        assert_eq!(t.transform(0.94), 9);
        assert_eq!(t.transform(0.96), 10);
        assert_eq!(t.transform(1.0), 10);
        let down = IntTween::new(10, 0);
        assert_eq!(down.transform(0.26), 7);
    }

    #[test]
    fn step_tween_floors() {
        let t = StepTween::new(0, 10);
        assert_eq!(t.transform(0.0), 0);
        assert_eq!(t.transform(0.19), 1);
        assert_eq!(t.transform(0.99), 9);
        assert_eq!(t.transform(1.0), 10);
        let down = StepTween::new(10, 0);
        // 10 - 2.5 = 7.5 floors to 7.
        assert_eq!(down.transform(0.25), 7);
        let neg = StepTween::new(0, -10);
        assert_eq!(neg.transform(0.15), -2);
    }

    fn three_part() -> TweenSequence<f64> {
        TweenSequence::new(vec![
            TweenSequenceItem::new(Tween::new(0.0, 10.0), 1.0),
            TweenSequenceItem::new(ConstantTween::new(10.0), 2.0),
            TweenSequenceItem::new(Tween::new(10.0, 0.0), 1.0),
        ])
        .unwrap()
    }

    #[test]
    fn tween_sequence_weights() {
        let s = three_part();
        assert_eq!(s.intervals(), &[(0.0, 0.25), (0.25, 0.75), (0.75, 1.0)]);
        assert_eq!(s.transform(0.0), 0.0);
        assert!(close(s.transform(0.125), 5.0));
        assert_eq!(s.transform(0.5), 10.0);
        assert!(close(s.transform(0.875), 5.0));
    }

    #[test]
    fn tween_sequence_boundaries() {
        let s = TweenSequence::new(vec![
            TweenSequenceItem::new(Tween::new(0.0, 1.0), 1.0),
            TweenSequenceItem::new(Tween::new(100.0, 200.0), 1.0),
        ])
        .unwrap();
        // t at the boundary belongs to the item that starts there.
        assert_eq!(s.transform(0.5), 100.0);
        assert!(close(s.transform(0.499_999_999_9), 1.0));
        // t = 1 is the last item's end.
        assert_eq!(s.transform(1.0), 200.0);
        // Out-of-range t is clamped.
        assert_eq!(s.transform(2.0), 200.0);
        assert_eq!(s.transform(-1.0), 0.0);
    }

    #[test]
    fn tween_sequence_zero_weight_item_is_skipped() {
        let s = TweenSequence::new(vec![
            TweenSequenceItem::new(Tween::new(0.0, 1.0), 1.0),
            TweenSequenceItem::new(ConstantTween::new(-5.0), 0.0),
            TweenSequenceItem::new(Tween::new(2.0, 3.0), 1.0),
        ])
        .unwrap();
        assert_eq!(s.transform(0.5), 2.0);
        assert_eq!(s.transform(1.0), 3.0);
    }

    #[test]
    fn tween_sequence_errors() {
        assert_eq!(
            TweenSequence::<f64>::new(vec![]).unwrap_err(),
            TweenSequenceError::Empty
        );
        assert_eq!(
            TweenSequence::new(vec![TweenSequenceItem::new(ConstantTween::new(1.0), 0.0)]).unwrap_err(),
            TweenSequenceError::ZeroTotalWeight
        );
        assert_eq!(
            TweenSequence::new(vec![TweenSequenceItem::new(ConstantTween::new(1.0), -1.0)]).unwrap_err(),
            TweenSequenceError::InvalidWeight
        );
        assert!(!TweenSequenceError::Empty.to_string().is_empty());
    }

    #[test]
    fn boxed_animatable() {
        let b: Box<dyn Animatable<f64>> = Box::new(Tween::new(0.0, 4.0));
        assert_eq!(b.transform(0.5), 2.0);
    }
}
