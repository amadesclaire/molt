//! Linear interpolation between values of the same type.

use molt_core::{
    Affine, Alignment, AlignmentDirectional, BorderRadius, BoxConstraints, Color, EdgeInsets,
    EdgeInsetsDirectional, Offset, RRect, Radius, Rect, Size,
};

use crate::util::lerp_double;

/// A type whose values can be blended linearly, as Flutter's `T.lerp` statics do.
///
/// `t = 0.0` gives `a`, `t = 1.0` gives `b`. Values of `t` outside `0.0..=1.0`
/// extrapolate, which curves that overshoot (such as `EASE_OUT_BACK`) rely on.
pub trait Lerp: Sized {
    /// The value `t` of the way from `a` to `b`.
    fn lerp(a: &Self, b: &Self, t: f64) -> Self;
}

impl Lerp for f64 {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        lerp_double(*a, *b, t)
    }
}

impl Lerp for f32 {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        // Narrowing the result back to f32 is the point of an f32 lerp.
        #[allow(clippy::cast_possible_truncation)]
        let v = lerp_double(f64::from(*a), f64::from(*b), t) as f32;
        v
    }
}

impl Lerp for Offset {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Offset::lerp(*a, *b, t)
    }
}

impl Lerp for Size {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Size::lerp(*a, *b, t)
    }
}

impl Lerp for Rect {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Rect::lerp(*a, *b, t)
    }
}

impl Lerp for Color {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        // Color components are f32, so t is narrowed to match.
        #[allow(clippy::cast_possible_truncation)]
        let t = t as f32;
        Color::lerp(*a, *b, t)
    }
}

impl Lerp for EdgeInsets {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        EdgeInsets::lerp(*a, *b, t)
    }
}

impl Lerp for EdgeInsetsDirectional {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        EdgeInsetsDirectional::lerp(*a, *b, t)
    }
}

impl Lerp for Radius {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Radius::lerp(*a, *b, t)
    }
}

impl Lerp for RRect {
    /// Flutter's `RRect.lerp`: radii below zero are clamped to zero.
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        RRect::lerp(*a, *b, t)
    }
}

impl Lerp for Affine {
    /// Flutter's `Matrix4Tween`: translation, rotation and scale are
    /// interpolated separately. See [`Affine::lerp`], and
    /// [`Affine::lerp_coeffs`] for the plain coefficient blend.
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Affine::lerp(*a, *b, t)
    }
}

impl Lerp for BorderRadius {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        BorderRadius::lerp(*a, *b, t)
    }
}

impl Lerp for Alignment {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Alignment::lerp(*a, *b, t)
    }
}

impl Lerp for AlignmentDirectional {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        AlignmentDirectional::lerp(*a, *b, t)
    }
}

impl Lerp for BoxConstraints {
    /// Flutter's `BoxConstraints.lerp`: an infinite bound in `a` stays infinite.
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        BoxConstraints::lerp(*a, *b, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f64_and_f32() {
        assert_eq!(<f64 as Lerp>::lerp(&10.0, &20.0, 0.25), 12.5);
        assert_eq!(<f64 as Lerp>::lerp(&10.0, &20.0, 1.5), 25.0);
        assert_eq!(<f32 as Lerp>::lerp(&0.0, &2.0, 0.5), 1.0);
    }

    #[test]
    fn geometry() {
        assert_eq!(
            <Offset as Lerp>::lerp(&Offset::new(0.0, 10.0), &Offset::new(10.0, 20.0), 0.5),
            Offset::new(5.0, 15.0)
        );
        assert_eq!(
            <Size as Lerp>::lerp(&Size::new(0.0, 0.0), &Size::new(100.0, 50.0), 0.1),
            Size::new(10.0, 5.0)
        );
        assert_eq!(
            <Rect as Lerp>::lerp(
                &Rect::from_ltrb(0.0, 0.0, 10.0, 10.0),
                &Rect::from_ltrb(10.0, 10.0, 30.0, 30.0),
                0.5
            ),
            Rect::from_ltrb(5.0, 5.0, 20.0, 20.0)
        );
        assert_eq!(
            <EdgeInsets as Lerp>::lerp(
                &EdgeInsets::all(0.0),
                &EdgeInsets::ltrb(4.0, 8.0, 12.0, 16.0),
                0.25
            ),
            EdgeInsets::ltrb(1.0, 2.0, 3.0, 4.0)
        );
    }

    #[test]
    fn color() {
        let c = <Color as Lerp>::lerp(&Color::BLACK, &Color::WHITE, 0.5);
        assert_eq!(c.to_rgba8(), [128, 128, 128, 255]);
        let c = <Color as Lerp>::lerp(&Color::TRANSPARENT, &Color::RED, 1.0);
        assert_eq!(c, Color::RED);
    }

    #[test]
    fn rrect_clamps_radii() {
        let a = RRect::from_rect_and_radius(Rect::from_ltrb(0.0, 0.0, 10.0, 10.0), Radius::circular(4.0));
        let b = RRect::from_rect_and_radius(Rect::from_ltrb(10.0, 10.0, 30.0, 30.0), Radius::circular(2.0));
        assert_eq!(<RRect as Lerp>::lerp(&a, &b, 0.0), a);
        assert_eq!(<RRect as Lerp>::lerp(&a, &b, 1.0), b);
        assert_eq!(
            <RRect as Lerp>::lerp(&a, &b, 0.5),
            RRect::from_rect_and_radius(Rect::from_ltrb(5.0, 5.0, 20.0, 20.0), Radius::circular(3.0))
        );
        // t = 3: radius 4 - 2 * 3 = -2 clamps to zero, edges run on.
        assert_eq!(
            <RRect as Lerp>::lerp(&a, &b, 3.0),
            RRect::from_rect_and_radius(Rect::from_ltrb(30.0, 30.0, 70.0, 70.0), Radius::ZERO)
        );
    }

    #[test]
    fn affine_decomposes() {
        let a = Affine::IDENTITY;
        let b = Affine::rotate(std::f64::consts::FRAC_PI_2);
        let mid = <Affine as Lerp>::lerp(&a, &b, 0.5);
        let h = 0.5_f64.sqrt();
        for (got, want) in mid.coeffs().iter().zip([h, h, -h, h, 0.0, 0.0]) {
            assert!((got - want).abs() < 1e-12, "{mid:?}");
        }
        assert_eq!(<Affine as Lerp>::lerp(&a, &b, 1.0), b);
        let shift = Affine::translate(Offset::new(10.0, 0.0));
        assert_eq!(
            <Affine as Lerp>::lerp(&a, &shift, 2.0),
            Affine::translate(Offset::new(20.0, 0.0))
        );
    }

    #[test]
    fn box_constraints_keep_infinity() {
        let a = BoxConstraints::new(0.0, f64::INFINITY, 10.0, 20.0);
        let b = BoxConstraints::new(10.0, 100.0, 20.0, 40.0);
        let c = <BoxConstraints as Lerp>::lerp(&a, &b, 0.5);
        assert_eq!(c, BoxConstraints::new(5.0, f64::INFINITY, 15.0, 30.0));
    }

    #[test]
    fn directional_radius_and_alignment() {
        assert_eq!(
            <EdgeInsetsDirectional as Lerp>::lerp(
                &EdgeInsetsDirectional::ZERO,
                &EdgeInsetsDirectional::from_steb(4.0, 8.0, 12.0, 16.0),
                0.5
            ),
            EdgeInsetsDirectional::from_steb(2.0, 4.0, 6.0, 8.0)
        );
        assert_eq!(
            <Radius as Lerp>::lerp(&Radius::ZERO, &Radius::elliptical(10.0, 20.0), 0.5),
            Radius::elliptical(5.0, 10.0)
        );
        assert_eq!(
            <BorderRadius as Lerp>::lerp(&BorderRadius::ZERO, &BorderRadius::circular(8.0), 0.25),
            BorderRadius::circular(2.0)
        );
        assert_eq!(
            <Alignment as Lerp>::lerp(&Alignment::TOP_LEFT, &Alignment::BOTTOM_RIGHT, 0.5),
            Alignment::CENTER
        );
        assert_eq!(
            <AlignmentDirectional as Lerp>::lerp(
                &AlignmentDirectional::TOP_START,
                &AlignmentDirectional::BOTTOM_END,
                0.75
            ),
            AlignmentDirectional::new(0.5, 0.5)
        );
    }
}
