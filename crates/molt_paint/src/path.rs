//! Vector paths made of lines and Bezier curves.

use std::f64::consts::{FRAC_PI_2, TAU};

use molt_core::{Affine, Offset, RRect, Radius, Rect};

/// Distance of the cubic control points from the ends of a quarter-circle
/// arc, as a fraction of the radius. `4/3 * (sqrt(2) - 1)`.
const KAPPA: f64 = 0.552_284_749_8;

/// How a [`Path`] decides which points are inside it, for filling,
/// clipping and [`Path::contains`].
///
/// Mirrors Flutter's `PathFillType`. Count how many times the path's
/// outline winds around a point, adding one for each clockwise turn and
/// subtracting one for each counterclockwise turn:
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PathFillType {
    /// Inside when the count is not zero. Flutter's default.
    #[default]
    NonZero,
    /// Inside when the count is odd.
    EvenOdd,
}

/// How close the line segments a curve is flattened into stay to the curve,
/// in logical pixels, for [`Path::contains`], [`Path::length`] and
/// [`Path::point_at`].
pub const FLATTEN_TOLERANCE: f64 = 0.01;

/// The most line segments one curve is flattened into. Only curves
/// thousands of pixels across reach it, and they are then flattened less
/// finely than [`FLATTEN_TOLERANCE`].
const MAX_CURVE_SEGMENTS: f64 = 4096.0;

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

/// The simple shape a [`Path`] was built as, if any. See [`Path::as_rect`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Rect(Rect),
    /// With the radii as drawn: negatives cleared and scaled to fit.
    RRect(RRect),
    /// The ellipse inscribed in the rectangle.
    Oval(Rect),
}

/// A 2D vector path.
///
/// Mirrors Flutter's `Path`. Stored as a flat list of [`PathEl`]s. Every
/// subpath starts with a [`PathEl::MoveTo`]: drawing with no current subpath
/// starts one at the origin, and drawing after [`close`](Self::close) starts
/// one at the start of the closed subpath, as in Flutter.
///
/// The [`fill_type`](Self::fill_type) says which points are inside. It is
/// [`PathFillType::NonZero`] unless set otherwise.
///
/// A path made by one [`add_rect`](Self::add_rect),
/// [`add_rrect`](Self::add_rrect), [`add_oval`](Self::add_oval) or
/// [`add_circle`](Self::add_circle) on an empty path, with nothing added
/// after it, remembers that shape: see [`as_rect`](Self::as_rect),
/// [`as_rrect`](Self::as_rrect) and [`as_oval`](Self::as_oval), which
/// backends use to draw blurs and shadows of the exact shape. Equality
/// compares the elements and fill type only.
#[derive(Clone, Debug, Default)]
pub struct Path {
    elements: Vec<PathEl>,
    fill_type: PathFillType,
    shape: Option<Shape>,
}

impl PartialEq for Path {
    fn eq(&self, other: &Self) -> bool {
        self.elements == other.elements && self.fill_type == other.fill_type
    }
}

impl Path {
    /// An empty path.
    pub const fn new() -> Self {
        Self {
            elements: Vec::new(),
            fill_type: PathFillType::NonZero,
            shape: None,
        }
    }

    /// The rectangle this path is, when it was built by a single
    /// [`add_rect`](Self::add_rect) (or [`add_rrect`](Self::add_rrect) of
    /// a rounded rectangle with no rounded corners) on an empty path, with
    /// nothing added since. Like Skia's `isRect`, but by construction: a
    /// rectangle drawn with [`line_to`](Self::line_to) is not recognized.
    pub fn as_rect(&self) -> Option<Rect> {
        match self.shape {
            Some(Shape::Rect(rect)) => Some(rect),
            _ => None,
        }
    }

    /// The rounded rectangle this path is, when it was built by a single
    /// [`add_rrect`](Self::add_rrect) with some rounded corner on an empty
    /// path, with nothing added since.
    ///
    /// The radii are the ones drawn: negative and half-zero corners are
    /// square, and radii too large for the sides are scaled down together.
    /// A rounded rectangle without rounded corners gives
    /// [`as_rect`](Self::as_rect) instead.
    pub fn as_rrect(&self) -> Option<RRect> {
        match self.shape {
            Some(Shape::RRect(rrect)) => Some(rrect),
            _ => None,
        }
    }

    /// The rectangle whose inscribed ellipse this path is, when it was
    /// built by a single [`add_oval`](Self::add_oval) or
    /// [`add_circle`](Self::add_circle) on an empty path, with nothing
    /// added since.
    pub fn as_oval(&self) -> Option<Rect> {
        match self.shape {
            Some(Shape::Oval(rect)) => Some(rect),
            _ => None,
        }
    }

    /// Records `shape` when the path was empty before it was added, and
    /// forgets any shape otherwise.
    fn record(&mut self, was_empty: bool, shape: Shape) {
        self.shape = was_empty.then_some(shape);
    }

    /// Which points are inside the path. [`PathFillType::NonZero`] by
    /// default.
    pub fn fill_type(&self) -> PathFillType {
        self.fill_type
    }

    /// Sets which points are inside the path.
    pub fn set_fill_type(&mut self, fill_type: PathFillType) -> &mut Self {
        self.fill_type = fill_type;
        self
    }

    /// Returns a copy with a different fill type.
    #[must_use]
    pub fn with_fill_type(mut self, fill_type: PathFillType) -> Self {
        self.fill_type = fill_type;
        self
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
        self.shape = None;
        self.elements.push(PathEl::MoveTo(point));
        self
    }

    /// Adds a straight line from the current point to `point`.
    pub fn line_to(&mut self, point: Offset) -> &mut Self {
        self.ensure_subpath();
        self.shape = None;
        self.elements.push(PathEl::LineTo(point));
        self
    }

    /// Adds a quadratic Bezier curve from the current point to `end`.
    pub fn quad_to(&mut self, control: Offset, end: Offset) -> &mut Self {
        self.ensure_subpath();
        self.shape = None;
        self.elements.push(PathEl::QuadTo(control, end));
        self
    }

    /// Adds a cubic Bezier curve from the current point to `end`.
    pub fn cubic_to(&mut self, control1: Offset, control2: Offset, end: Offset) -> &mut Self {
        self.ensure_subpath();
        self.shape = None;
        self.elements.push(PathEl::CubicTo(control1, control2, end));
        self
    }

    /// Closes the current subpath. Does nothing when there is no open subpath.
    pub fn close(&mut self) -> &mut Self {
        if matches!(self.elements.last(), Some(el) if *el != PathEl::Close) {
            self.shape = None;
            self.elements.push(PathEl::Close);
        }
        self
    }

    /// Adds `rect` as a closed subpath, clockwise from the top-left corner.
    pub fn add_rect(&mut self, rect: Rect) -> &mut Self {
        let was_empty = self.is_empty();
        self.move_to(rect.top_left())
            .line_to(Offset::new(rect.right, rect.top))
            .line_to(rect.bottom_right())
            .line_to(Offset::new(rect.left, rect.bottom))
            .close();
        self.record(was_empty, Shape::Rect(rect));
        self
    }

    /// Adds the circle around `center` with `radius` as a closed subpath:
    /// [`add_oval`](Self::add_oval) of the square around it.
    pub fn add_circle(&mut self, center: Offset, radius: f64) -> &mut Self {
        self.add_oval(Rect::from_center(center, 2.0 * radius, 2.0 * radius))
    }

    /// Adds the ellipse inscribed in `rect` as a closed subpath.
    ///
    /// The subpath starts at the middle of the right edge and runs clockwise
    /// (on a y-down screen) through four cubic Bezier quarter arcs.
    pub fn add_oval(&mut self, rect: Rect) -> &mut Self {
        let was_empty = self.is_empty();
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
            .close();
        self.record(was_empty, Shape::Oval(rect));
        self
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
        let was_empty = self.is_empty();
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
        self.close();
        self.record(
            was_empty,
            Shape::RRect(RRect::from_rect_and_corners(r, tl, tr, br, bl)),
        );
        self
    }

    /// Adds an arc of the ellipse inscribed in `rect` as a new open subpath,
    /// as Flutter's `Path.addArc` does.
    ///
    /// The arc starts at `start_angle` and turns through `sweep_angle`, in
    /// radians clockwise on screen from the positive x axis. Sweeps beyond
    /// a full turn either way are cut to a full turn. The arc is made of
    /// cubic Bezier segments of at most a quarter turn each, which stay
    /// within about 0.03% of the radius of the true ellipse. A sweep of
    /// zero adds nothing.
    pub fn add_arc(&mut self, rect: Rect, start_angle: f64, sweep_angle: f64) -> &mut Self {
        if sweep_angle == 0.0 || !sweep_angle.is_finite() || !start_angle.is_finite() {
            return self;
        }
        let sweep = sweep_angle.clamp(-TAU, TAU);
        let c = rect.center();
        let (rx, ry) = (rect.width() / 2.0, rect.height() / 2.0);
        let at = |angle: f64| Offset::new(c.dx + rx * angle.cos(), c.dy + ry * angle.sin());
        // The tangent direction at `angle`, scaled by the radii.
        let tangent = |angle: f64| Offset::new(-rx * angle.sin(), ry * angle.cos());
        let pieces = (sweep.abs() / FRAC_PI_2).ceil().max(1.0);
        let step = sweep / pieces;
        // Control point distance for a circular arc of `step` radians.
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        self.move_to(at(start_angle));
        let mut angle = start_angle;
        // `pieces` is between 1 and 4.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let count = pieces as u32;
        for i in 1..=count {
            let next = if i == count {
                start_angle + sweep
            } else {
                angle + step
            };
            self.cubic_to(
                at(angle) + tangent(angle) * k,
                at(next) - tangent(next) * k,
                at(next),
            );
            angle = next;
        }
        self
    }

    /// A copy of the path with every point and control point mapped by
    /// `transform`, Flutter's `Path.transform`. The fill type is kept, and
    /// so is a recognized shape (see [`as_rect`](Self::as_rect)) when the
    /// transform only translates and scales by positive factors.
    #[must_use]
    pub fn transform(&self, transform: &Affine) -> Self {
        let map = |p: Offset| transform.transform_point(p);
        let elements = self
            .elements
            .iter()
            .map(|el| match *el {
                PathEl::MoveTo(p) => PathEl::MoveTo(map(p)),
                PathEl::LineTo(p) => PathEl::LineTo(map(p)),
                PathEl::QuadTo(c, p) => PathEl::QuadTo(map(c), map(p)),
                PathEl::CubicTo(c1, c2, p) => PathEl::CubicTo(map(c1), map(c2), map(p)),
                PathEl::Close => PathEl::Close,
            })
            .collect();
        Self {
            elements,
            fill_type: self.fill_type,
            shape: self.shape.and_then(|shape| map_shape(shape, transform)),
        }
    }

    /// Whether `point` is inside the path, Flutter's `Path.contains`.
    ///
    /// Uses the path's [`fill_type`](Self::fill_type). Every subpath counts
    /// as closed, as when filling. Curves (including the ones
    /// [`add_oval`](Self::add_oval), [`add_rrect`](Self::add_rrect) and
    /// [`add_arc`](Self::add_arc) make) are flattened into line segments
    /// within [`FLATTEN_TOLERANCE`] of the curve, so the answer is exact
    /// for points further than that from a curve. Points exactly on an
    /// edge may land either way.
    pub fn contains(&self, point: Offset) -> bool {
        let winding = self.winding_number(point);
        match self.fill_type {
            PathFillType::NonZero => winding != 0,
            PathFillType::EvenOdd => winding % 2 != 0,
        }
    }

    /// How many times the outline winds around `point`, clockwise on screen
    /// counting positive. Every subpath counts as closed.
    pub fn winding_number(&self, point: Offset) -> i32 {
        let mut winding = 0;
        self.for_each_segment(true, |segment| winding += segment.winding(point));
        winding
    }

    /// The total length of the path's outline: the length of every
    /// subpath, one after the other. A subpath counts its closing line
    /// only when it was [`close`](Self::close)d. Curves are measured along
    /// line segments within [`FLATTEN_TOLERANCE`] of the curve, which is
    /// slightly short of the true length (by well under 0.01% for curves
    /// with radii of a few pixels or more).
    ///
    /// A light version of Flutter's `PathMetrics`, which measures each
    /// contour separately.
    pub fn length(&self) -> f64 {
        let mut length = 0.0;
        self.for_each_segment(false, |segment| {
            segment.flatten(|a, b| length += (b - a).distance());
        });
        length
    }

    /// The point `distance` along the outline, measured as
    /// [`length`](Self::length) measures, or `None` when `distance` is
    /// negative, past the end, or not a number, or the path is empty.
    ///
    /// Subpaths follow one another with no gap between them: the end of
    /// one subpath and the start of the next are at the same distance, and
    /// the end wins. Flutter's `PathMetric.getTangentForOffset` measures one
    /// contour at a time instead.
    pub fn point_at(&self, distance: f64) -> Option<Offset> {
        if distance.is_nan() || distance < 0.0 {
            return None;
        }
        let mut travelled = 0.0;
        let mut found = None;
        let mut first = None;
        self.for_each_segment(false, |segment| {
            segment.flatten(|a, b| {
                first.get_or_insert(a);
                if found.is_some() {
                    return;
                }
                let step = (b - a).distance();
                if travelled + step >= distance {
                    let t = if step > 0.0 {
                        (distance - travelled) / step
                    } else {
                        0.0
                    };
                    found = Some(Offset::lerp(a, b, t));
                }
                travelled += step;
            });
        });
        if found.is_none() && distance == 0.0 {
            // A path with no length still has a start, if it has a point.
            return first.or_else(|| match self.elements.first() {
                Some(PathEl::MoveTo(p)) => Some(*p),
                _ => None,
            });
        }
        found
    }

    /// Calls `f` with every drawn segment of the path, in order.
    ///
    /// Each [`PathEl::Close`] adds the line back to the subpath's start.
    /// With `close_open_subpaths`, subpaths that were left open get that
    /// line too, as when filling.
    fn for_each_segment(&self, close_open_subpaths: bool, mut f: impl FnMut(Segment)) {
        // The start of the open subpath, if there is one.
        let mut start: Option<Offset> = None;
        let mut current = Offset::ZERO;
        let close = |start: Offset, current: Offset, f: &mut dyn FnMut(Segment)| {
            if current != start {
                f(Segment::Line(current, start));
            }
        };
        for el in &self.elements {
            match *el {
                PathEl::MoveTo(p) => {
                    if let (true, Some(s)) = (close_open_subpaths, start) {
                        close(s, current, &mut f);
                    }
                    start = Some(p);
                    current = p;
                }
                PathEl::LineTo(p) => {
                    f(Segment::Line(current, p));
                    current = p;
                }
                PathEl::QuadTo(c, p) => {
                    f(Segment::Quad(current, c, p));
                    current = p;
                }
                PathEl::CubicTo(c1, c2, p) => {
                    f(Segment::Cubic(current, c1, c2, p));
                    current = p;
                }
                PathEl::Close => {
                    if let Some(s) = start.take() {
                        close(s, current, &mut f);
                        current = s;
                    }
                }
            }
        }
        if let (true, Some(s)) = (close_open_subpaths, start) {
            close(s, current, &mut f);
        }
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

/// One drawn piece of a path, with its start point.
#[derive(Clone, Copy, Debug)]
enum Segment {
    Line(Offset, Offset),
    Quad(Offset, Offset, Offset),
    Cubic(Offset, Offset, Offset, Offset),
}

impl Segment {
    /// The first and last points.
    fn ends(self) -> (Offset, Offset) {
        match self {
            Self::Line(a, b) | Self::Quad(a, _, b) | Self::Cubic(a, _, _, b) => (a, b),
        }
    }

    /// The bounding box of the points and control points, which contains
    /// the curve.
    fn hull(self) -> Rect {
        let points: &[Offset] = match &self {
            Self::Line(a, b) => &[*a, *b],
            Self::Quad(a, c, b) => &[*a, *c, *b],
            Self::Cubic(a, c1, c2, b) => &[*a, *c1, *c2, *b],
        };
        points
            .iter()
            .fold(Rect::from_points(points[0], points[0]), |r, &p| {
                r.expand_to_include(Rect::from_points(p, p))
            })
    }

    /// How many line segments keep within [`FLATTEN_TOLERANCE`] of the
    /// curve, by the bound on the distance between a curve and its chords
    /// for evenly spaced parameters: `max |B''| / (8 n^2)`.
    fn pieces(self) -> u32 {
        let bound = match self {
            Self::Line(..) => return 1,
            // B'' = 2 (p0 - 2 p1 + p2).
            Self::Quad(a, c, b) => 2.0 * (a - c * 2.0 + b).distance(),
            // |B''| <= 6 max(|p0 - 2 p1 + p2|, |p1 - 2 p2 + p3|).
            Self::Cubic(a, c1, c2, b) => {
                6.0 * (a - c1 * 2.0 + c2).distance().max((c1 - c2 * 2.0 + b).distance())
            }
        };
        let n = (bound / (8.0 * FLATTEN_TOLERANCE)).sqrt().ceil();
        if n.is_nan() {
            return 1;
        }
        // Clamped to 1..=MAX_CURVE_SEGMENTS, so the cast is exact.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let n = n.clamp(1.0, MAX_CURVE_SEGMENTS) as u32;
        n
    }

    /// The point at parameter `t`.
    fn eval(self, t: f64) -> Offset {
        let u = 1.0 - t;
        match self {
            Self::Line(a, b) => Offset::lerp(a, b, t),
            Self::Quad(a, c, b) => a * (u * u) + c * (2.0 * u * t) + b * (t * t),
            Self::Cubic(a, c1, c2, b) => {
                a * (u * u * u) + c1 * (3.0 * u * u * t) + c2 * (3.0 * u * t * t) + b * (t * t * t)
            }
        }
    }

    /// Calls `f` with the line segments the curve is flattened into, in
    /// order.
    fn flatten(self, mut f: impl FnMut(Offset, Offset)) {
        let (start, end) = self.ends();
        let n = self.pieces();
        let mut prev = start;
        for i in 1..n {
            let p = self.eval(f64::from(i) / f64::from(n));
            f(prev, p);
            prev = p;
        }
        f(prev, end);
    }

    /// How many times the segment crosses the horizontal ray from `point`
    /// to the right, downward crossings counting +1 and upward ones -1.
    fn winding(self, point: Offset) -> i32 {
        let hull = self.hull();
        // The crossing rule is half-open in y, so a segment that ends at
        // or above `point`'s line, or starts below it, cannot cross.
        if point.dy < hull.top || point.dy >= hull.bottom || point.dx > hull.right {
            return 0;
        }
        let (start, end) = self.ends();
        if point.dx < hull.left {
            // Every crossing is to the right of the point, and the net
            // count depends only on where the segment starts and ends.
            return line_winding(start, end, point);
        }
        let mut winding = 0;
        self.flatten(|a, b| winding += line_winding(a, b, point));
        winding
    }
}

/// The crossing count of the line from `a` to `b` with the ray from `point`
/// to the right: Sunday's winding rule, half-open in y.
fn line_winding(a: Offset, b: Offset, point: Offset) -> i32 {
    // Positive when `point` is on the right of the line from `a` to `b`
    // as seen on a y-down screen.
    let side = (b.dx - a.dx) * (point.dy - a.dy) - (point.dx - a.dx) * (b.dy - a.dy);
    if a.dy <= point.dy {
        if b.dy > point.dy && side > 0.0 {
            return 1;
        }
    } else if b.dy <= point.dy && side < 0.0 {
        return -1;
    }
    0
}

/// `shape` mapped by `transform`, or `None` unless the transform only
/// translates and scales by positive factors, which keeps every corner
/// where it was.
fn map_shape(shape: Shape, transform: &Affine) -> Option<Shape> {
    let [a, b, c, d, _, _] = transform.coeffs();
    if !(b == 0.0 && c == 0.0 && a > 0.0 && d > 0.0) {
        return None;
    }
    let map = |rect: Rect| {
        let (tl, br) = (
            transform.transform_point(rect.top_left()),
            transform.transform_point(rect.bottom_right()),
        );
        Rect::from_ltrb(tl.dx, tl.dy, br.dx, br.dy)
    };
    let radius = |r: Radius| Radius::elliptical(r.x * a, r.y * d);
    Some(match shape {
        Shape::Rect(rect) => Shape::Rect(map(rect)),
        Shape::Oval(rect) => Shape::Oval(map(rect)),
        Shape::RRect(rrect) => Shape::RRect(RRect::from_rect_and_corners(
            map(rrect.rect),
            radius(rrect.top_left),
            radius(rrect.top_right),
            radius(rrect.bottom_right),
            radius(rrect.bottom_left),
        )),
    })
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

    fn polygon(points: &[(f64, f64)]) -> Path {
        let mut p = Path::new();
        for (i, &(x, y)) in points.iter().enumerate() {
            if i == 0 {
                p.move_to(pt(x, y));
            } else {
                p.line_to(pt(x, y));
            }
        }
        p.close();
        p
    }

    #[test]
    fn contains_triangle() {
        let tri = polygon(&[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)]);
        assert!(tri.contains(pt(2.0, 2.0)));
        assert!(tri.contains(pt(4.9, 4.9)));
        // x + y = 10.2 > 10: past the hypotenuse, inside the bounds.
        assert!(!tri.contains(pt(5.1, 5.1)));
        assert!(!tri.contains(pt(6.0, 6.0)));
        assert!(!tri.contains(pt(-1.0, 5.0)));
        assert!(!tri.contains(pt(5.0, -0.5)));
        // The same triangle left open is filled as if closed.
        let mut open = Path::new();
        open.move_to(pt(0.0, 0.0))
            .line_to(pt(10.0, 0.0))
            .line_to(pt(0.0, 10.0));
        assert!(open.contains(pt(2.0, 2.0)));
        assert!(!open.contains(pt(6.0, 6.0)));
        // Clockwise on screen winds +1, counterclockwise -1.
        assert_eq!(tri.winding_number(pt(2.0, 2.0)), 1);
        let ccw = polygon(&[(0.0, 0.0), (0.0, 10.0), (10.0, 0.0)]);
        assert_eq!(ccw.winding_number(pt(2.0, 2.0)), -1);
        assert!(ccw.contains(pt(2.0, 2.0)));
        assert!(!Path::new().contains(Offset::ZERO));
    }

    #[test]
    fn contains_rounded_rect_corners() {
        let rect = Rect::from_ltrb(0.0, 0.0, 100.0, 50.0);
        let mut p = Path::new();
        p.add_rrect(RRect::from_rect_and_radius(rect, Radius::circular(20.0)));
        assert!(p.contains(pt(50.0, 25.0)));
        assert!(p.contains(pt(50.0, 0.5)));
        // Inside the bounds but outside the corner arcs. The top-left arc
        // is centered on (20, 20): (3, 3) is 24.0 from it.
        assert!(!p.contains(pt(3.0, 3.0)));
        assert!(!p.contains(pt(97.0, 47.0)));
        assert!(!p.contains(pt(1.0, 49.0)));
        // Just inside the arc: (6, 6) is 19.80 from (20, 20), 0.2 inside.
        assert!(p.contains(pt(6.0, 6.0)));
        assert!(p.contains(pt(94.0, 44.0)));
        // Just outside: (5.8, 5.8) is 20.08 from it.
        assert!(!p.contains(pt(5.8, 5.8)));
        // An elliptical corner, 40 by 10, on the top right: centered on
        // (60, 10). (90, 3): ((90-60)/40)^2 + ((3-10)/10)^2 = 1.0525, out.
        let mut e = Path::new();
        e.add_rrect(RRect::from_rect_and_corners(
            rect,
            Radius::ZERO,
            Radius::elliptical(40.0, 10.0),
            Radius::ZERO,
            Radius::ZERO,
        ));
        assert!(!e.contains(pt(90.0, 3.0)));
        // (85, 4): 0.390625 + 0.36 = 0.75, in.
        assert!(e.contains(pt(85.0, 4.0)));
        assert!(e.contains(pt(1.0, 1.0)));
    }

    #[test]
    fn contains_with_a_hole_under_both_fill_rules() {
        // Outer and inner squares, both clockwise.
        let mut same = polygon(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]);
        same.move_to(pt(25.0, 25.0))
            .line_to(pt(75.0, 25.0))
            .line_to(pt(75.0, 75.0))
            .line_to(pt(25.0, 75.0))
            .close();
        let hole = pt(50.0, 50.0);
        let ring = pt(10.0, 50.0);
        assert_eq!(same.winding_number(hole), 2);
        assert_eq!(same.winding_number(ring), 1);
        assert!(same.contains(hole));
        assert!(same.contains(ring));
        let even_odd = same.clone().with_fill_type(PathFillType::EvenOdd);
        assert!(!even_odd.contains(hole));
        assert!(even_odd.contains(ring));
        assert!(!even_odd.contains(pt(150.0, 50.0)));

        // Inner square counterclockwise: a hole under both rules.
        let mut opposite = polygon(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]);
        opposite
            .move_to(pt(25.0, 25.0))
            .line_to(pt(25.0, 75.0))
            .line_to(pt(75.0, 75.0))
            .line_to(pt(75.0, 25.0))
            .close();
        assert_eq!(opposite.winding_number(hole), 0);
        assert!(!opposite.contains(hole));
        assert!(opposite.contains(ring));
        opposite.set_fill_type(PathFillType::EvenOdd);
        assert_eq!(opposite.fill_type(), PathFillType::EvenOdd);
        assert!(!opposite.contains(hole));
        assert!(opposite.contains(ring));
        assert_eq!(Path::new().fill_type(), PathFillType::NonZero);
    }

    #[test]
    fn contains_near_the_edge_of_a_cubic_blob() {
        // A dome: the cubic from (0, 0) to (100, 0) with controls at
        // (0, -40) and (100, -40), closed by the straight base. At t = 0.5
        // the curve is at 0.125 * 0 + 0.375 * (0 + 100) + 0.125 * 100 = 50
        // across and 0.375 * -40 * 2 = -30 up, its highest point.
        let mut blob = Path::new();
        blob.move_to(pt(0.0, 0.0))
            .cubic_to(pt(0.0, -40.0), pt(100.0, -40.0), pt(100.0, 0.0))
            .close();
        assert!(blob.contains(pt(50.0, -29.95)));
        assert!(!blob.contains(pt(50.0, -30.05)));
        assert!(blob.contains(pt(50.0, -0.05)));
        assert!(!blob.contains(pt(50.0, 0.05)));
        // At t = 0.25: x = 3 * 0.75 * 0.0625 * 100 + 0.015625 * 100 = 15.625,
        // y = (3 * 0.5625 * 0.25 + 3 * 0.75 * 0.0625) * -40 = -22.5.
        assert!(blob.contains(pt(15.625, -22.45)));
        assert!(!blob.contains(pt(15.625, -22.55)));

        // A circle from add_oval: the quarter arcs pass exactly through
        // the 45 degree points, (50 + 50 cos 45, 50 + 50 sin 45) =
        // (85.3553, 85.3553).
        let mut circle = Path::new();
        circle.add_oval(Rect::from_ltrb(0.0, 0.0, 100.0, 100.0));
        assert!(circle.contains(pt(85.30, 85.30)));
        assert!(!circle.contains(pt(85.41, 85.41)));
        assert!(circle.contains(pt(50.0, 0.05)));
        assert!(!circle.contains(pt(50.0, -0.05)));
    }

    #[test]
    fn contains_quads_and_arcs() {
        // A quadratic dome: from (0, 0) to (100, 0) through control
        // (50, -60) peaks at t = 0.5, y = 0.5 * -60 = -30.
        let mut dome = Path::new();
        dome.move_to(pt(0.0, 0.0))
            .quad_to(pt(50.0, -60.0), pt(100.0, 0.0))
            .close();
        assert!(dome.contains(pt(50.0, -29.95)));
        assert!(!dome.contains(pt(50.0, -30.05)));

        // A half disc from add_arc, closed by its diameter.
        let mut half = Path::new();
        half.add_arc(Rect::from_ltrb(0.0, 0.0, 100.0, 100.0), 0.0, std::f64::consts::PI);
        half.close();
        assert!(half.contains(pt(50.0, 99.0)));
        assert!(half.contains(pt(50.0, 51.0)));
        assert!(!half.contains(pt(50.0, 49.0)));
        assert!(!half.contains(pt(50.0, 100.5)));
        // (50 + 50 cos 60, 50 + 50 sin 60) = (75, 93.3013) is on the arc.
        assert!(half.contains(pt(75.0, 93.25)));
        assert!(!half.contains(pt(75.0, 93.36)));
    }

    #[test]
    fn add_arc_shape() {
        let rect = Rect::from_ltrb(0.0, 0.0, 20.0, 10.0);
        let mut quarter = Path::new();
        quarter.add_arc(rect, 0.0, std::f64::consts::FRAC_PI_2);
        let els = quarter.elements();
        assert_eq!(els.len(), 2);
        assert_eq!(els[0], PathEl::MoveTo(pt(20.0, 5.0)));
        // One quarter: the same cubic add_oval uses.
        let PathEl::CubicTo(c1, c2, e) = els[1] else {
            panic!("expected a cubic");
        };
        assert!(close_to(c1, pt(20.0, 5.0 + 5.0 * KAPPA)));
        assert!(close_to(c2, pt(10.0 + 10.0 * KAPPA, 10.0)));
        assert!(close_to(e, pt(10.0, 10.0)));
        // A counterclockwise half turn is two quarters, ending on the left.
        let mut half = Path::new();
        half.add_arc(rect, 0.0, -std::f64::consts::PI);
        assert_eq!(half.elements().len(), 3);
        assert!(close_to(
            end_point(half.elements()[2]).unwrap_or_default(),
            pt(0.0, 5.0)
        ));
        assert!(close_to(
            end_point(half.elements()[1]).unwrap_or_default(),
            pt(10.0, 0.0)
        ));
        // More than a full turn is cut to one: four quarters.
        let mut full = Path::new();
        full.add_arc(rect, 0.0, 10.0);
        assert_eq!(full.elements().len(), 5);
        let mut none = Path::new();
        none.add_arc(rect, 1.0, 0.0);
        assert!(none.is_empty());
    }

    #[test]
    fn transform_maps_every_point() {
        let mut p = Path::new();
        p.move_to(pt(1.0, 2.0))
            .quad_to(pt(3.0, 4.0), pt(5.0, 6.0))
            .cubic_to(pt(7.0, 8.0), pt(9.0, 10.0), pt(11.0, 12.0))
            .close();
        let p = p.with_fill_type(PathFillType::EvenOdd);
        let t = Affine::translate(Offset::new(10.0, 0.0)) * Affine::scale(2.0, -1.0);
        let moved = p.transform(&t);
        assert_eq!(
            moved.elements(),
            &[
                PathEl::MoveTo(pt(12.0, -2.0)),
                PathEl::QuadTo(pt(16.0, -4.0), pt(20.0, -6.0)),
                PathEl::CubicTo(pt(24.0, -8.0), pt(28.0, -10.0), pt(32.0, -12.0)),
                PathEl::Close,
            ]
        );
        assert_eq!(moved.fill_type(), PathFillType::EvenOdd);
        assert_eq!(moved.bounds(), Rect::from_ltrb(12.0, -12.0, 32.0, -2.0));
        // Containment follows the transform.
        let tri = polygon(&[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0)]);
        let rotated = tri.transform(&Affine::rotate(std::f64::consts::PI));
        assert!(rotated.contains(pt(-2.0, -2.0)));
        assert!(!rotated.contains(pt(2.0, 2.0)));
    }

    #[test]
    fn length_and_point_at() {
        // A closed square counts its closing side.
        let square = polygon(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
        assert_eq!(square.length(), 40.0);
        assert_eq!(square.point_at(0.0), Some(pt(0.0, 0.0)));
        assert_eq!(square.point_at(15.0), Some(pt(10.0, 5.0)));
        assert_eq!(square.point_at(35.0), Some(pt(0.0, 5.0)));
        assert_eq!(square.point_at(40.0), Some(pt(0.0, 0.0)));
        assert_eq!(square.point_at(40.5), None);
        assert_eq!(square.point_at(-1.0), None);
        assert_eq!(square.point_at(f64::NAN), None);
        // An open polyline does not.
        let mut open = Path::new();
        open.move_to(pt(0.0, 0.0))
            .line_to(pt(3.0, 4.0))
            .line_to(pt(3.0, 10.0));
        assert_eq!(open.length(), 11.0);
        assert_eq!(open.point_at(5.0), Some(pt(3.0, 4.0)));
        assert_eq!(open.point_at(8.0), Some(pt(3.0, 7.0)));
        // Two subpaths follow each other, with no gap.
        let mut two = open.clone();
        two.move_to(pt(100.0, 0.0)).line_to(pt(110.0, 0.0));
        assert_eq!(two.length(), 21.0);
        assert_eq!(two.point_at(16.0), Some(pt(105.0, 0.0)));
        // A circle of radius 50: 2 pi 50 = 314.159, the flattened outline
        // is short by under 0.01, and the kappa cubics are long by about
        // 0.027% of the radius at most.
        let mut circle = Path::new();
        circle.add_oval(Rect::from_ltrb(0.0, 0.0, 100.0, 100.0));
        let length = circle.length();
        assert!((length - 100.0 * std::f64::consts::PI).abs() < 0.05, "{length}");
        let quarter = circle.point_at(length / 4.0).unwrap_or_default();
        assert!(close_to_within(quarter, pt(50.0, 100.0), 0.05), "{quarter:?}");
        // Empty paths have no length and no points; a lone point has one.
        assert_eq!(Path::new().length(), 0.0);
        assert_eq!(Path::new().point_at(0.0), None);
        let mut lone = Path::new();
        lone.move_to(pt(4.0, 5.0));
        assert_eq!(lone.point_at(0.0), Some(pt(4.0, 5.0)));
        assert_eq!(lone.point_at(1.0), None);
    }

    fn close_to_within(a: Offset, b: Offset, eps: f64) -> bool {
        (a.dx - b.dx).abs() < eps && (a.dy - b.dy).abs() < eps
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

    #[test]
    fn simple_shapes_are_recognized() {
        let rect = Rect::from_ltrb(10.0, 20.0, 110.0, 70.0);
        let mut r = Path::new();
        r.add_rect(rect);
        assert_eq!(r.as_rect(), Some(rect));
        assert_eq!((r.as_rrect(), r.as_oval()), (None, None));

        let mut o = Path::new();
        o.add_oval(rect);
        assert_eq!(o.as_oval(), Some(rect));
        assert_eq!((o.as_rect(), o.as_rrect()), (None, None));

        let mut c = Path::new();
        c.add_circle(pt(50.0, 50.0), 20.0);
        assert_eq!(c.as_oval(), Some(Rect::from_ltrb(30.0, 30.0, 70.0, 70.0)));

        let rounded = RRect::from_rect_and_radius(rect, Radius::circular(8.0));
        let mut rr = Path::new();
        rr.add_rrect(rounded);
        assert_eq!(rr.as_rrect(), Some(rounded));
        assert_eq!((rr.as_rect(), rr.as_oval()), (None, None));

        // Radii come back as drawn: negatives cleared, scaled to fit.
        let mut big = Path::new();
        big.add_rrect(RRect::from_rect_and_corners(
            rect,
            Radius::circular(60.0),
            Radius::circular(60.0),
            Radius::circular(-3.0),
            Radius::elliptical(4.0, 0.0),
        ));
        let drawn = big.as_rrect().unwrap_or_default();
        assert_eq!(drawn.top_left, Radius::circular(50.0));
        assert_eq!(drawn.top_right, Radius::circular(50.0));
        assert_eq!(drawn.bottom_right, Radius::ZERO);
        assert_eq!(drawn.bottom_left, Radius::ZERO);

        // A rounded rectangle without rounded corners is a rectangle.
        let mut square = Path::new();
        square.add_rrect(RRect::from(rect));
        assert_eq!(square.as_rect(), Some(rect));
        assert_eq!(square.as_rrect(), None);
    }

    #[test]
    fn shapes_are_forgotten_when_more_is_added() {
        let rect = Rect::from_ltrb(0.0, 0.0, 10.0, 10.0);
        let mut two = Path::new();
        two.add_rect(rect).add_rect(rect.shift(pt(20.0, 0.0)));
        assert_eq!(two.as_rect(), None);

        let mut after = Path::new();
        after.add_oval(rect).line_to(pt(30.0, 30.0));
        assert_eq!(after.as_oval(), None);

        let mut moved = Path::new();
        moved.add_rect(rect).move_to(pt(5.0, 5.0));
        assert_eq!(moved.as_rect(), None);

        let mut prefix = Path::new();
        prefix.move_to(pt(1.0, 1.0)).add_oval(rect);
        assert_eq!(prefix.as_oval(), None);

        let mut arc = Path::new();
        arc.add_arc(rect, 0.0, TAU);
        assert_eq!((arc.as_rect(), arc.as_rrect(), arc.as_oval()), (None, None, None));

        // A hand-drawn rectangle is the same path but not recognized.
        let hand = polygon(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]);
        let mut built = Path::new();
        built.add_rect(rect);
        assert_eq!(hand, built);
        assert_eq!(hand.as_rect(), None);

        // An extra close and a fill type change keep the shape.
        built.close().set_fill_type(PathFillType::EvenOdd);
        assert_eq!(built.as_rect(), Some(rect));
    }

    #[test]
    fn transform_keeps_shapes_under_scale_and_translate() {
        let rounded = RRect::from_rect_and_corners(
            Rect::from_ltrb(0.0, 0.0, 40.0, 20.0),
            Radius::circular(4.0),
            Radius::ZERO,
            Radius::elliptical(2.0, 3.0),
            Radius::ZERO,
        );
        let mut p = Path::new();
        p.add_rrect(rounded);
        let t = Affine::translate(pt(5.0, 6.0)) * Affine::scale(2.0, 3.0);
        let mapped = p.transform(&t).as_rrect().unwrap_or_default();
        assert_eq!(mapped.rect, Rect::from_ltrb(5.0, 6.0, 85.0, 66.0));
        assert_eq!(mapped.top_left, Radius::elliptical(8.0, 12.0));
        assert_eq!(mapped.bottom_right, Radius::elliptical(4.0, 9.0));
        assert_eq!(p.transform(&Affine::rotate(0.3)).as_rrect(), None);
        assert_eq!(p.transform(&Affine::scale(-1.0, 1.0)).as_rrect(), None);
    }
}
