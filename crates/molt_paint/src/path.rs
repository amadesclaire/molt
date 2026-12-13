//! Vector paths made of lines and Bezier curves.

use molt_core::{Offset, RRect, Radius, Rect};

/// Distance of the cubic control points from the ends of a quarter-circle
/// arc, as a fraction of the radius. `4/3 * (sqrt(2) - 1)`.
const KAPPA: f64 = 0.552_284_749_8;

/// One element of a [`Path`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathEl {
    /// Starts a new subpath at the point.
    MoveTo(Offset),
    /// A straight line from the current point.
    LineTo(Offset),
    /// A quadratic Bezier curve: control point, end point.
    QuadTo(Offset, Offset),
    /// A cubic Bezier curve: first control point, second control point, end point.
    CubicTo(Offset, Offset, Offset),
    /// Closes the current subpath with a straight line back to its start.
    Close,
}

/// A 2D vector path.
///
/// Mirrors Flutter's `Path`. Stored as a flat list of [`PathEl`]s. Every
/// subpath starts with a [`PathEl::MoveTo`]: drawing with no current subpath
/// starts one at the origin, and drawing after [`close`](Self::close) starts
/// one at the start of the closed subpath, as in Flutter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    elements: Vec<PathEl>,
}

impl Path {
    /// An empty path.
    pub const fn new() -> Self {
        Self { elements: Vec::new() }
    }

    /// The elements of the path, in order.
    pub fn elements(&self) -> &[PathEl] {
        &self.elements
    }

    /// Whether the path has no elements.
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// Starts a new subpath at `point`.
    pub fn move_to(&mut self, point: Offset) -> &mut Self {
        self.elements.push(PathEl::MoveTo(point));
        self
    }

    /// Adds a straight line from the current point to `point`.
    pub fn line_to(&mut self, point: Offset) -> &mut Self {
        self.ensure_subpath();
        self.elements.push(PathEl::LineTo(point));
        self
    }

    /// Adds a quadratic Bezier curve from the current point to `end`.
    pub fn quad_to(&mut self, control: Offset, end: Offset) -> &mut Self {
        self.ensure_subpath();
        self.elements.push(PathEl::QuadTo(control, end));
        self
    }

    /// Adds a cubic Bezier curve from the current point to `end`.
    pub fn cubic_to(&mut self, control1: Offset, control2: Offset, end: Offset) -> &mut Self {
        self.ensure_subpath();
        self.elements.push(PathEl::CubicTo(control1, control2, end));
        self
    }

    /// Closes the current subpath. Does nothing when there is no open subpath.
    pub fn close(&mut self) -> &mut Self {
        if matches!(self.elements.last(), Some(el) if *el != PathEl::Close) {
            self.elements.push(PathEl::Close);
        }
        self
    }

    /// Adds `rect` as a closed subpath, clockwise from the top-left corner.
    pub fn add_rect(&mut self, rect: Rect) -> &mut Self {
        self.move_to(rect.top_left())
            .line_to(Offset::new(rect.right, rect.top))
            .line_to(rect.bottom_right())
            .line_to(Offset::new(rect.left, rect.bottom))
            .close()
    }

    /// Adds the ellipse inscribed in `rect` as a closed subpath.
    ///
    /// The subpath starts at the middle of the right edge and runs clockwise
    /// (on a y-down screen) through four cubic Bezier quarter arcs.
    pub fn add_oval(&mut self, rect: Rect) -> &mut Self {
        let c = rect.center();
        let rx = rect.width() / 2.0;
        let ry = rect.height() / 2.0;
        let kx = rx * KAPPA;
        let ky = ry * KAPPA;
        let p = |dx: f64, dy: f64| Offset::new(c.dx + dx, c.dy + dy);
        self.move_to(p(rx, 0.0))
            .cubic_to(p(rx, ky), p(kx, ry), p(0.0, ry))
            .cubic_to(p(-kx, ry), p(-rx, ky), p(-rx, 0.0))
            .cubic_to(p(-rx, -ky), p(-kx, -ry), p(0.0, -ry))
            .cubic_to(p(kx, -ry), p(rx, -ky), p(rx, 0.0))
            .close()
    }

    /// Adds `rrect` as a closed subpath.
    ///
    /// The subpath starts at the end of the top-left corner on the top edge
    /// and runs clockwise. Each rounded corner is one cubic Bezier quarter
    /// arc. Negative radii count as zero, and when the radii on one side add
    /// up to more than that side's length, all radii are scaled down by the
    /// same factor so they fit, as in Flutter. A rounded rectangle with no
    /// rounded corners is added as with [`add_rect`](Self::add_rect).
    pub fn add_rrect(&mut self, rrect: RRect) -> &mut Self {
        if rrect.is_rect() {
            return self.add_rect(rrect.rect);
        }
        let r = rrect.rect;
        let [tl, tr, br, bl] = fitted_radii(rrect);

        self.move_to(Offset::new(r.left + tl.x, r.top));
        self.line_to(Offset::new(r.right - tr.x, r.top));
        if tr.x > 0.0 {
            self.cubic_to(
                Offset::new(r.right - tr.x + tr.x * KAPPA, r.top),
                Offset::new(r.right, r.top + tr.y - tr.y * KAPPA),
                Offset::new(r.right, r.top + tr.y),
            );
        }
        self.line_to(Offset::new(r.right, r.bottom - br.y));
        if br.x > 0.0 {
            self.cubic_to(
                Offset::new(r.right, r.bottom - br.y + br.y * KAPPA),
                Offset::new(r.right - br.x + br.x * KAPPA, r.bottom),
                Offset::new(r.right - br.x, r.bottom),
            );
        }
        self.line_to(Offset::new(r.left + bl.x, r.bottom));
        if bl.x > 0.0 {
            self.cubic_to(
                Offset::new(r.left + bl.x - bl.x * KAPPA, r.bottom),
                Offset::new(r.left, r.bottom - bl.y + bl.y * KAPPA),
                Offset::new(r.left, r.bottom - bl.y),
            );
        }
        self.line_to(Offset::new(r.left, r.top + tl.y));
        if tl.x > 0.0 {
            self.cubic_to(
                Offset::new(r.left, r.top + tl.y - tl.y * KAPPA),
                Offset::new(r.left + tl.x - tl.x * KAPPA, r.top),
                Offset::new(r.left + tl.x, r.top),
            );
        }
        self.close()
    }

    /// The bounding box of every point and control point in the path.
    ///
    /// Conservative: Bezier curves stay inside the hull of their control
    /// points, so the result always contains the curve, and is exact for
    /// lines, rectangles, ovals and rounded rectangles. An empty path gives
    /// [`Rect::ZERO`].
    pub fn bounds(&self) -> Rect {
        let mut bounds: Option<Rect> = None;
        let mut add = |p: Offset| {
            let point = Rect::from_points(p, p);
            bounds = Some(bounds.map_or(point, |b| b.expand_to_include(point)));
        };
        for el in &self.elements {
            match *el {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => add(p),
                PathEl::QuadTo(c, e) => {
                    add(c);
                    add(e);
                }
                PathEl::CubicTo(c1, c2, e) => {
                    add(c1);
                    add(c2);
                    add(e);
                }
                PathEl::Close => {}
            }
        }
        bounds.unwrap_or(Rect::ZERO)
    }

    /// Makes sure a subpath is open before a drawing element is added.
    fn ensure_subpath(&mut self) {
        match self.elements.last() {
            None => self.elements.push(PathEl::MoveTo(Offset::ZERO)),
            Some(PathEl::Close) => {
                let start = self
                    .elements
                    .iter()
                    .rev()
                    .find_map(|el| match el {
                        PathEl::MoveTo(p) => Some(*p),
                        _ => None,
                    })
                    .unwrap_or(Offset::ZERO);
                self.elements.push(PathEl::MoveTo(start));
            }
            Some(_) => {}
        }
    }
}

/// The corner radii of `rrect` in the order top-left, top-right,
/// bottom-right, bottom-left, with negatives and half-zero corners set to
/// zero and all radii scaled so adjacent corners do not overlap.
fn fitted_radii(rrect: RRect) -> [Radius; 4] {
    let clean = |r: Radius| {
        if r.x <= 0.0 || r.y <= 0.0 { Radius::ZERO } else { r }
    };
    let radii = [
        clean(rrect.top_left),
        clean(rrect.top_right),
        clean(rrect.bottom_right),
        clean(rrect.bottom_left),
    ];
    let [tl, tr, br, bl] = radii;
    let w = rrect.rect.width().abs();
    let h = rrect.rect.height().abs();
    let fit = |side: f64, sum: f64| if sum > side { side / sum } else { 1.0 };
    let scale = fit(w, tl.x + tr.x)
        .min(fit(w, bl.x + br.x))
        .min(fit(h, tl.y + bl.y))
        .min(fit(h, tr.y + br.y));
    if scale < 1.0 {
        radii.map(|r| Radius::elliptical(r.x * scale, r.y * scale))
    } else {
        radii
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f64, y: f64) -> Offset {
        Offset::new(x, y)
    }

    fn end_point(el: PathEl) -> Option<Offset> {
        match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CubicTo(_, _, p) => {
                Some(p)
            }
            PathEl::Close => None,
        }
    }

    fn close_to(a: Offset, b: Offset) -> bool {
        (a.dx - b.dx).abs() < 1e-9 && (a.dy - b.dy).abs() < 1e-9
    }

    #[test]
    fn builds_elements_in_order() {
        let mut p = Path::new();
        p.move_to(pt(1.0, 2.0))
            .line_to(pt(3.0, 4.0))
            .quad_to(pt(5.0, 6.0), pt(7.0, 8.0))
            .cubic_to(pt(9.0, 10.0), pt(11.0, 12.0), pt(13.0, 14.0))
            .close();
        assert_eq!(
            p.elements(),
            &[
                PathEl::MoveTo(pt(1.0, 2.0)),
                PathEl::LineTo(pt(3.0, 4.0)),
                PathEl::QuadTo(pt(5.0, 6.0), pt(7.0, 8.0)),
                PathEl::CubicTo(pt(9.0, 10.0), pt(11.0, 12.0), pt(13.0, 14.0)),
                PathEl::Close,
            ]
        );
        assert!(!p.is_empty());
        assert!(Path::new().is_empty());
    }

    #[test]
    fn implicit_move_to() {
        let mut p = Path::new();
        p.line_to(pt(5.0, 5.0));
        assert_eq!(p.elements()[0], PathEl::MoveTo(Offset::ZERO));

        let mut q = Path::new();
        q.move_to(pt(1.0, 1.0))
            .line_to(pt(2.0, 1.0))
            .close()
            .line_to(pt(3.0, 3.0));
        assert_eq!(
            &q.elements()[3..],
            &[PathEl::MoveTo(pt(1.0, 1.0)), PathEl::LineTo(pt(3.0, 3.0))]
        );
    }

    #[test]
    fn close_is_not_repeated_or_dangling() {
        let mut p = Path::new();
        p.close();
        assert!(p.is_empty());
        p.move_to(Offset::ZERO).line_to(pt(1.0, 0.0)).close().close();
        assert_eq!(p.elements().len(), 3);
    }

    #[test]
    fn rect_path() {
        let mut p = Path::new();
        p.add_rect(Rect::from_ltrb(1.0, 2.0, 3.0, 4.0));
        assert_eq!(
            p.elements(),
            &[
                PathEl::MoveTo(pt(1.0, 2.0)),
                PathEl::LineTo(pt(3.0, 2.0)),
                PathEl::LineTo(pt(3.0, 4.0)),
                PathEl::LineTo(pt(1.0, 4.0)),
                PathEl::Close,
            ]
        );
        assert_eq!(p.bounds(), Rect::from_ltrb(1.0, 2.0, 3.0, 4.0));
    }

    #[test]
    fn bounds_include_control_points() {
        assert_eq!(Path::new().bounds(), Rect::ZERO);
        let mut p = Path::new();
        p.move_to(pt(10.0, 10.0)).quad_to(pt(20.0, -5.0), pt(30.0, 10.0));
        assert_eq!(p.bounds(), Rect::from_ltrb(10.0, -5.0, 30.0, 10.0));
        p.cubic_to(pt(40.0, 50.0), pt(-1.0, 0.0), pt(5.0, 5.0));
        assert_eq!(p.bounds(), Rect::from_ltrb(-1.0, -5.0, 40.0, 50.0));

        let mut single = Path::new();
        single.move_to(pt(3.0, 4.0));
        assert_eq!(single.bounds(), Rect::from_ltrb(3.0, 4.0, 3.0, 4.0));
    }

    #[test]
    fn oval_path_shape() {
        let rect = Rect::from_ltrb(0.0, 0.0, 20.0, 10.0);
        let mut p = Path::new();
        p.add_oval(rect);
        let els = p.elements();
        assert_eq!(els.len(), 6);
        assert_eq!(els[0], PathEl::MoveTo(pt(20.0, 5.0)));
        assert!(els[1..5].iter().all(|e| matches!(e, PathEl::CubicTo(..))));
        assert_eq!(end_point(els[1]), Some(pt(10.0, 10.0)));
        assert_eq!(end_point(els[2]), Some(pt(0.0, 5.0)));
        assert_eq!(end_point(els[3]), Some(pt(10.0, 0.0)));
        assert_eq!(end_point(els[4]), Some(pt(20.0, 5.0)));
        assert_eq!(els[5], PathEl::Close);
        // First control point sits on the tangent at the start, kappa * ry down.
        let PathEl::CubicTo(c1, c2, _) = els[1] else {
            panic!("expected a cubic");
        };
        assert!(close_to(c1, pt(20.0, 5.0 + 5.0 * KAPPA)));
        assert!(close_to(c2, pt(10.0 + 10.0 * KAPPA, 10.0)));
        assert_eq!(p.bounds(), rect);
    }

    #[test]
    fn oval_arc_midpoint_is_on_circle() {
        // A cubic quarter arc with kappa control points passes through the
        // 45-degree point of the circle.
        let mut p = Path::new();
        p.add_oval(Rect::from_ltrb(-1.0, -1.0, 1.0, 1.0));
        let PathEl::CubicTo(c1, c2, e) = p.elements()[1] else {
            panic!("expected a cubic");
        };
        let s = pt(1.0, 0.0);
        let mid = (s + c1 * 3.0 + c2 * 3.0 + e) * 0.125;
        assert!((mid.distance() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn rrect_path_shape() {
        let rect = Rect::from_ltrb(0.0, 0.0, 100.0, 50.0);
        let mut p = Path::new();
        p.add_rrect(RRect::from_rect_and_radius(rect, Radius::circular(10.0)));
        let els = p.elements();
        // move, then (line, cubic) per corner, then close.
        assert_eq!(els.len(), 1 + 4 * 2 + 1);
        assert_eq!(els[0], PathEl::MoveTo(pt(10.0, 0.0)));
        assert_eq!(els[1], PathEl::LineTo(pt(90.0, 0.0)));
        assert_eq!(end_point(els[2]), Some(pt(100.0, 10.0)));
        assert_eq!(els[3], PathEl::LineTo(pt(100.0, 40.0)));
        assert_eq!(end_point(els[4]), Some(pt(90.0, 50.0)));
        assert_eq!(els[5], PathEl::LineTo(pt(10.0, 50.0)));
        assert_eq!(end_point(els[6]), Some(pt(0.0, 40.0)));
        assert_eq!(els[7], PathEl::LineTo(pt(0.0, 10.0)));
        // Ends where it started, then closes.
        assert_eq!(end_point(els[8]), Some(pt(10.0, 0.0)));
        assert_eq!(els[9], PathEl::Close);
        for (i, el) in els.iter().enumerate() {
            if i % 2 == 0 && (2..=8).contains(&i) {
                assert!(matches!(el, PathEl::CubicTo(..)), "element {i} should be a cubic");
            }
        }
        // Top-right corner control points.
        let PathEl::CubicTo(c1, c2, _) = els[2] else {
            panic!("expected a cubic");
        };
        assert!(close_to(c1, pt(90.0 + 10.0 * KAPPA, 0.0)));
        assert!(close_to(c2, pt(100.0, 10.0 - 10.0 * KAPPA)));
        assert_eq!(p.bounds(), rect);
    }

    #[test]
    fn rrect_with_square_corners_skips_curves() {
        let rect = Rect::from_ltrb(0.0, 0.0, 10.0, 10.0);
        let mut plain = Path::new();
        plain.add_rrect(RRect::from(rect));
        let mut expected = Path::new();
        expected.add_rect(rect);
        assert_eq!(plain, expected);

        let mut one = Path::new();
        one.add_rrect(RRect::from_rect_and_corners(
            rect,
            Radius::ZERO,
            Radius::circular(2.0),
            Radius::ZERO,
            Radius::ZERO,
        ));
        let cubics = one
            .elements()
            .iter()
            .filter(|e| matches!(e, PathEl::CubicTo(..)))
            .count();
        assert_eq!(cubics, 1);
        assert_eq!(one.elements()[0], PathEl::MoveTo(Offset::ZERO));
        assert_eq!(one.elements().last(), Some(&PathEl::Close));
    }

    #[test]
    fn rrect_radii_are_scaled_to_fit() {
        // Radii of 30 on a 40-wide rect overlap; they shrink to 20 each.
        let rect = Rect::from_ltrb(0.0, 0.0, 40.0, 100.0);
        let mut p = Path::new();
        p.add_rrect(RRect::from_rect_and_radius(rect, Radius::circular(30.0)));
        let els = p.elements();
        assert_eq!(els[0], PathEl::MoveTo(pt(20.0, 0.0)));
        assert_eq!(els[1], PathEl::LineTo(pt(20.0, 0.0)));
        assert_eq!(end_point(els[2]), Some(pt(40.0, 20.0)));
        assert_eq!(p.bounds(), rect);
    }
}
