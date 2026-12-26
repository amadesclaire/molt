//! Box decorations: background color, border, rounded corners and shadows.
//!
//! A port of Flutter's `BoxDecoration`, `Border`, `BorderSide` and
//! `BoxShadow`, together with the painting code from Flutter's
//! `_BoxDecorationPainter` and `Border.paint`. Painting only uses the
//! existing [`Canvas`] operations.

use molt_core::{BorderRadius, Color, EdgeInsets, Offset, RRect, Radius, Rect, Size, TextDirection};

use crate::{BlendMode, Canvas, DecorationImage, GradientSpec, Paint, Path, PathEl};

/// Whether a border side is drawn.
///
/// Mirrors Flutter's `BorderStyle`. Defaults to [`Solid`](Self::Solid), as
/// `BorderSide` does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BorderStyle {
    /// The side is not drawn.
    None,
    /// The side is drawn as a solid line.
    #[default]
    Solid,
}

/// One side of a [`Border`].
///
/// Mirrors Flutter's `BorderSide`, without `strokeAlign`: the border always
/// lies inside the box, which is Flutter's default
/// (`BorderSide.strokeAlignInside`). The default is a solid black side one
/// logical pixel wide, as in Flutter.
///
/// Unlike Flutter, a side with zero width paints nothing. Flutter draws it
/// as a hairline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderSide {
    /// The color of the side.
    pub color: Color,
    /// The width of the side, in logical pixels, measured inward from the
    /// edge of the box.
    pub width: f64,
    /// Whether the side is drawn.
    pub style: BorderStyle,
}

impl BorderSide {
    /// A side that is not drawn and takes no space.
    pub const NONE: Self = Self {
        color: Color::BLACK,
        width: 0.0,
        style: BorderStyle::None,
    };

    /// A solid side.
    pub const fn new(color: Color, width: f64) -> Self {
        Self {
            color,
            width,
            style: BorderStyle::Solid,
        }
    }

    /// Returns a copy with a different style.
    pub const fn with_style(mut self, style: BorderStyle) -> Self {
        self.style = style;
        self
    }

    /// Whether this side paints anything: solid and wider than zero.
    pub fn is_visible(self) -> bool {
        self.style == BorderStyle::Solid && self.width > 0.0
    }

    /// The width this side covers when painted: its width when visible,
    /// otherwise zero.
    fn painted_width(self) -> f64 {
        if self.is_visible() { self.width } else { 0.0 }
    }

    /// Linear interpolation between two sides.
    ///
    /// Ported from Flutter's `BorderSide.lerp`. When the styles differ, the
    /// result is solid and a [`BorderStyle::None`] end fades in or out as a
    /// transparent version of its color. A negative interpolated width
    /// gives [`NONE`](Self::NONE).
    pub fn lerp(a: Self, b: Self, t: f64) -> Self {
        if t == 0.0 {
            return a;
        }
        if t == 1.0 {
            return b;
        }
        let width = lerp(a.width, b.width, t);
        if width < 0.0 {
            return Self::NONE;
        }
        let t = lerp_t(t);
        if a.style == b.style {
            return Self {
                color: Color::lerp(a.color, b.color, t),
                width,
                style: a.style,
            };
        }
        let faded = |side: Self| match side.style {
            BorderStyle::Solid => side.color,
            BorderStyle::None => side.color.with_alpha(0.0),
        };
        Self::new(Color::lerp(faded(a), faded(b), t), width)
    }

    /// This side scaled by `t`, Flutter's `BorderSide.scale`.
    ///
    /// The width is multiplied by `t` and kept at or above zero. The color
    /// stays. A `t` of zero or less makes the side [`BorderStyle::None`].
    pub fn scale(self, t: f64) -> Self {
        Self {
            color: self.color,
            width: (self.width * t).max(0.0),
            style: if t <= 0.0 { BorderStyle::None } else { self.style },
        }
    }
}

impl Default for BorderSide {
    fn default() -> Self {
        Self::new(Color::BLACK, 1.0)
    }
}

/// A border with a separate [`BorderSide`] for each edge of a box.
///
/// Mirrors Flutter's `Border`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Border {
    /// The top side.
    pub top: BorderSide,
    /// The right side.
    pub right: BorderSide,
    /// The bottom side.
    pub bottom: BorderSide,
    /// The left side.
    pub left: BorderSide,
}

impl Border {
    /// No border on any side.
    pub const NONE: Self = Self::all(BorderSide::NONE);

    /// The same side on every edge.
    pub const fn all(side: BorderSide) -> Self {
        Self {
            top: side,
            right: side,
            bottom: side,
            left: side,
        }
    }

    /// `vertical` on the left and right edges, `horizontal` on the top and
    /// bottom edges, as Flutter's `Border.symmetric` does.
    pub const fn symmetric(vertical: BorderSide, horizontal: BorderSide) -> Self {
        Self {
            top: horizontal,
            right: vertical,
            bottom: horizontal,
            left: vertical,
        }
    }

    /// Returns a copy with a different top side.
    pub const fn with_top(mut self, side: BorderSide) -> Self {
        self.top = side;
        self
    }

    /// Returns a copy with a different right side.
    pub const fn with_right(mut self, side: BorderSide) -> Self {
        self.right = side;
        self
    }

    /// Returns a copy with a different bottom side.
    pub const fn with_bottom(mut self, side: BorderSide) -> Self {
        self.bottom = side;
        self
    }

    /// Returns a copy with a different left side.
    pub const fn with_left(mut self, side: BorderSide) -> Self {
        self.left = side;
        self
    }

    /// The space the border takes up inside the box: each side's width.
    ///
    /// As in Flutter, this counts a side's width even when its style is
    /// [`BorderStyle::None`].
    pub fn dimensions(&self) -> EdgeInsets {
        EdgeInsets::ltrb(
            self.left.width,
            self.top.width,
            self.right.width,
            self.bottom.width,
        )
    }

    /// Whether all four sides have the same color, width and style.
    pub fn is_uniform(&self) -> bool {
        self.top == self.right && self.top == self.bottom && self.top == self.left
    }

    /// Linear interpolation between two borders, side by side, Flutter's
    /// `Border.lerp` for two borders. See [`BorderSide::lerp`].
    pub fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Self {
            top: BorderSide::lerp(a.top, b.top, t),
            right: BorderSide::lerp(a.right, b.right, t),
            bottom: BorderSide::lerp(a.bottom, b.bottom, t),
            left: BorderSide::lerp(a.left, b.left, t),
        }
    }

    /// Every side scaled by `t`, Flutter's `Border.scale`. See
    /// [`BorderSide::scale`].
    pub fn scale(&self, t: f64) -> Self {
        Self {
            top: self.top.scale(t),
            right: self.right.scale(t),
            bottom: self.bottom.scale(t),
            left: self.left.scale(t),
        }
    }

    /// Flutter's `Border.lerp` with either side possibly missing: a missing
    /// border is the other one scaled toward nothing.
    fn lerp_opt(a: Option<&Self>, b: Option<&Self>, t: f64) -> Option<Self> {
        match (a, b) {
            (None, None) => None,
            (None, Some(b)) => Some(b.scale(t)),
            (Some(a), None) => Some(a.scale(1.0 - t)),
            (Some(a), Some(b)) => Some(Self::lerp(a, b, t)),
        }
    }

    /// Paints the border inside `rect`, following Flutter's `Border.paint`.
    ///
    /// `border_radius` must already be `None` for circles and for zero
    /// radii.
    fn paint(&self, canvas: &mut Canvas, rect: Rect, shape: BoxShape, border_radius: Option<BorderRadius>) {
        if self.is_uniform() {
            let side = self.top;
            if !side.is_visible() {
                return;
            }
            let stroke = Paint::stroke(side.color, side.width);
            match (shape, border_radius) {
                (BoxShape::Circle, _) => {
                    let radius = (rect.size().shortest_side() - side.width) / 2.0;
                    canvas.draw_circle(rect.center(), radius, &stroke);
                }
                (BoxShape::Rectangle, Some(radius)) => {
                    paint_ring(
                        canvas,
                        radius.to_rrect(rect),
                        EdgeInsets::all(side.width),
                        side.color,
                    );
                }
                (BoxShape::Rectangle, None) => {
                    canvas.draw_rect(rect.deflate(side.width / 2.0), &stroke);
                }
            }
            return;
        }

        let sides = [self.top, self.right, self.bottom, self.left];
        let mut colors: Vec<Color> = Vec::new();
        for side in sides.iter().filter(|s| s.is_visible()) {
            if !colors.contains(&side.color) {
                colors.push(side.color);
            }
        }
        let widths = EdgeInsets::ltrb(
            self.left.painted_width(),
            self.top.painted_width(),
            self.right.painted_width(),
            self.bottom.painted_width(),
        );
        let outer = match (shape, border_radius) {
            (BoxShape::Circle, _) => Some(circle_rrect(rect)),
            (BoxShape::Rectangle, Some(radius)) => Some(radius.to_rrect(rect)),
            (BoxShape::Rectangle, None) => None,
        };
        match (outer, colors.as_slice()) {
            (_, []) => {}
            (None, _) => self.paint_sides(canvas, rect, widths),
            (Some(outer), [color]) => paint_ring(canvas, outer, widths, *color),
            (Some(outer), _) => {
                // Flutter refuses this case with an assertion. Clip the
                // mitered sides to the rounded outline instead.
                canvas.save();
                if shape == BoxShape::Circle {
                    let mut clip = Path::new();
                    clip.add_oval(outer.rect);
                    canvas.clip_path(&clip);
                } else {
                    canvas.clip_rrect(outer);
                }
                self.paint_sides(canvas, outer.rect, widths);
                canvas.restore();
            }
        }
    }

    /// Paints each visible side as a filled trapezoid with mitered corners,
    /// as Flutter's `paintBorder` does.
    fn paint_sides(&self, canvas: &mut Canvas, rect: Rect, w: EdgeInsets) {
        let (l, t, r, b) = (rect.left, rect.top, rect.right, rect.bottom);
        let p = Offset::new;
        let trapezoids = [
            (
                self.top,
                [
                    p(l, t),
                    p(r, t),
                    p(r - w.right, t + w.top),
                    p(l + w.left, t + w.top),
                ],
            ),
            (
                self.right,
                [
                    p(r, t),
                    p(r, b),
                    p(r - w.right, b - w.bottom),
                    p(r - w.right, t + w.top),
                ],
            ),
            (
                self.bottom,
                [
                    p(r, b),
                    p(l, b),
                    p(l + w.left, b - w.bottom),
                    p(r - w.right, b - w.bottom),
                ],
            ),
            (
                self.left,
                [
                    p(l, b),
                    p(l, t),
                    p(l + w.left, t + w.top),
                    p(l + w.left, b - w.bottom),
                ],
            ),
        ];
        for (side, [p0, p1, p2, p3]) in trapezoids {
            if !side.is_visible() {
                continue;
            }
            let mut path = Path::new();
            path.move_to(p0).line_to(p1).line_to(p2).line_to(p3).close();
            canvas.draw_path(&path, &Paint::fill(side.color));
        }
    }
}

impl Default for Border {
    fn default() -> Self {
        Self::NONE
    }
}

/// The shape of a [`BoxDecoration`].
///
/// Mirrors Flutter's `BoxShape`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BoxShape {
    /// The box itself, optionally with rounded corners.
    #[default]
    Rectangle,
    /// The largest circle centered in the box: its diameter is the box's
    /// shorter side.
    Circle,
}

/// A shadow cast by a box.
///
/// Mirrors Flutter's `BoxShadow` (without `blurStyle`, which defaults to
/// normal). [`BoxDecoration::paint`] draws each shadow as Flutter does: the
/// decoration's shape around the box moved by `offset` and grown by
/// `spread_radius`, filled with [`to_paint`](Self::to_paint), which blurs it
/// with [`blur_sigma`](Self::blur_sigma).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxShadow {
    /// The shadow color.
    pub color: Color,
    /// How far the shadow is moved from the box.
    pub offset: Offset,
    /// How soft the shadow's edge is, in logical pixels. See
    /// [`blur_sigma`](Self::blur_sigma).
    pub blur_radius: f64,
    /// How much the shadow grows beyond the box before blurring. Negative
    /// values shrink it.
    pub spread_radius: f64,
}

impl BoxShadow {
    /// Creates a shadow.
    pub const fn new(color: Color, offset: Offset, blur_radius: f64, spread_radius: f64) -> Self {
        Self {
            color,
            offset,
            blur_radius,
            spread_radius,
        }
    }

    /// The standard deviation of the Gaussian blur this shadow asks for.
    ///
    /// Flutter's `Shadow.convertRadiusToSigma`: `radius * 0.57735 + 0.5`, or
    /// zero for no blur.
    pub fn blur_sigma(&self) -> f64 {
        if self.blur_radius > 0.0 {
            self.blur_radius * 0.57735 + 0.5
        } else {
            0.0
        }
    }

    /// The paint the shadow is drawn with, Flutter's `BoxShadow.toPaint`:
    /// the shadow color, blurred by [`blur_sigma`](Self::blur_sigma) when
    /// that is above zero.
    pub fn to_paint(&self) -> Paint {
        let paint = Paint::fill(self.color);
        let sigma = self.blur_sigma();
        if sigma > 0.0 {
            paint.with_mask_blur(sigma)
        } else {
            paint
        }
    }

    /// The rectangle the shadow of a box covering `rect` occupies before
    /// blurring: `rect` moved by the offset and grown by the spread.
    pub fn bounds(&self, rect: Rect) -> Rect {
        rect.shift(self.offset).inflate(self.spread_radius)
    }

    /// Linear interpolation between two shadows, Flutter's `BoxShadow.lerp`.
    ///
    /// Every field is interpolated on its own. Values of `t` outside
    /// `0.0..=1.0` extrapolate and are not clamped, so a blur or spread
    /// can go negative (a negative blur paints sharp).
    pub fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Self {
            color: Color::lerp(a.color, b.color, lerp_t(t)),
            offset: Offset::lerp(a.offset, b.offset, t),
            blur_radius: lerp(a.blur_radius, b.blur_radius, t),
            spread_radius: lerp(a.spread_radius, b.spread_radius, t),
        }
    }

    /// This shadow scaled by `factor`, Flutter's `BoxShadow.scale`.
    ///
    /// The offset, blur radius and spread radius are multiplied by
    /// `factor`. The color is left alone, so a shadow scaled toward zero
    /// shrinks rather than fades, as in Flutter.
    pub fn scale(&self, factor: f64) -> Self {
        Self {
            color: self.color,
            offset: self.offset * factor,
            blur_radius: self.blur_radius * factor,
            spread_radius: self.spread_radius * factor,
        }
    }

    /// Interpolates two shadow lists, Flutter's `BoxShadow.lerpList`.
    ///
    /// Shadows at the same index are interpolated with
    /// [`lerp`](Self::lerp). When one list is longer, its extra shadows
    /// are scaled toward nothing: an extra shadow of `a` by `1 - t`, an
    /// extra shadow of `b` by `t` (see [`scale`](Self::scale)). The result
    /// has as many shadows as the longer list. An empty list stands for
    /// Flutter's `null`.
    pub fn lerp_list(a: &[Self], b: &[Self], t: f64) -> Vec<Self> {
        let common = a.len().min(b.len());
        let mut out = Vec::with_capacity(a.len().max(b.len()));
        out.extend(a.iter().zip(b).map(|(a, b)| Self::lerp(a, b, t)));
        out.extend(a.iter().skip(common).map(|s| s.scale(1.0 - t)));
        out.extend(b.iter().skip(common).map(|s| s.scale(t)));
        out
    }
}

impl Default for BoxShadow {
    fn default() -> Self {
        Self::new(Color::BLACK, Offset::ZERO, 0.0, 0.0)
    }
}

/// How to paint a box: background color, border, rounded corners, shadows.
///
/// Mirrors Flutter's `BoxDecoration`. A `border_radius` only applies to [`BoxShape::Rectangle`]. Flutter asserts
/// that a circle has none. Here it is ignored.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoxDecoration {
    /// The background fill, painted behind the border.
    pub color: Option<Color>,
    /// A gradient filling the background, resolved against the box.
    ///
    /// As in Flutter, the background is one paint: the gradient replaces
    /// the color's hue, and only `color`'s alpha still applies, scaling the
    /// gradient.
    pub gradient: Option<GradientSpec>,
    /// How the background is combined with what is below it. `None` means
    /// [`BlendMode::SrcOver`].
    pub background_blend_mode: Option<BlendMode>,
    /// The border, painted on top of the background.
    pub border: Option<Border>,
    /// Rounded corners for the background, border and shadows of a
    /// rectangle.
    pub border_radius: Option<BorderRadius>,
    /// Shadows, painted first, in order.
    pub box_shadow: Vec<BoxShadow>,
    /// Rectangle or circle.
    pub shape: BoxShape,
    /// An image painted over the background color or gradient and under
    /// the border, clipped to the shape.
    pub image: Option<DecorationImage>,
}

impl BoxDecoration {
    /// A decoration that paints nothing.
    pub const fn new() -> Self {
        Self {
            color: None,
            gradient: None,
            background_blend_mode: None,
            border: None,
            border_radius: None,
            box_shadow: Vec::new(),
            shape: BoxShape::Rectangle,
            image: None,
        }
    }

    /// Returns a copy with a background color.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Returns a copy with a background gradient.
    pub fn with_gradient(mut self, gradient: GradientSpec) -> Self {
        self.gradient = Some(gradient);
        self
    }

    /// Returns a copy whose background is combined with `mode`.
    pub fn with_background_blend_mode(mut self, mode: BlendMode) -> Self {
        self.background_blend_mode = Some(mode);
        self
    }

    /// Returns a copy with a border.
    pub fn with_border(mut self, border: Border) -> Self {
        self.border = Some(border);
        self
    }

    /// Returns a copy with rounded corners.
    pub fn with_border_radius(mut self, border_radius: BorderRadius) -> Self {
        self.border_radius = Some(border_radius);
        self
    }

    /// Returns a copy with `shadows` in place of the current shadows.
    pub fn with_box_shadow(mut self, shadows: Vec<BoxShadow>) -> Self {
        self.box_shadow = shadows;
        self
    }

    /// Returns a copy with one more shadow, painted after the others.
    pub fn with_shadow(mut self, shadow: BoxShadow) -> Self {
        self.box_shadow.push(shadow);
        self
    }

    /// Returns a copy with a different shape.
    pub fn with_shape(mut self, shape: BoxShape) -> Self {
        self.shape = shape;
        self
    }

    /// Returns a copy with a background image.
    pub fn with_image(mut self, image: DecorationImage) -> Self {
        self.image = Some(image);
        self
    }

    /// Interpolates two decorations, Flutter's `BoxDecoration.lerp`.
    ///
    /// - Both missing gives `None`.
    /// - One missing: the other is [`scale`](Self::scale)d toward nothing,
    ///   `b` by `t` or `a` by `1 - t`.
    /// - Otherwise `t == 0.0` gives `a` and `t == 1.0` gives `b` unchanged,
    ///   and in between each field is interpolated:
    ///   - `color`: Flutter's `Color.lerp`, where a missing color is the
    ///     other one fading in or out by alpha
    ///   - `gradient`: [`GradientSpec::lerp`], or the other gradient scaled
    ///     toward nothing when one is missing
    ///   - `border`: [`Border::lerp`], or the other border scaled
    ///     ([`Border::scale`]) when one is missing
    ///   - `border_radius`: [`BorderRadius::lerp`], or the other radius
    ///     multiplied by `t` (or `1 - t`) when one is missing
    ///   - `box_shadow`: [`BoxShadow::lerp_list`]
    ///   - `shape`: `a`'s below `t = 0.5`, `b`'s from there on. The shapes
    ///     are not blended. A circle ignores its border radius, so a radius
    ///     interpolated toward a circle only shows once the shape switches.
    ///   - `background_blend_mode`: switches at `t = 0.5` like the shape.
    ///     Flutter drops it (the result has none); switching keeps the
    ///     ends of an animation looking like the ends.
    ///   - `image`: switches at `t = 0.5`, as in Flutter. Images are not
    ///     cross-faded.
    pub fn lerp(a: Option<&Self>, b: Option<&Self>, t: f64) -> Option<Self> {
        let (a, b) = match (a, b) {
            (None, None) => return None,
            (None, Some(b)) => return Some(b.scale(t)),
            (Some(a), None) => return Some(a.scale(1.0 - t)),
            (Some(a), Some(b)) => (a, b),
        };
        if t == 0.0 {
            return Some(a.clone());
        }
        if t == 1.0 {
            return Some(b.clone());
        }
        let color = match (a.color, b.color) {
            (None, None) => None,
            (None, Some(b)) => Some(b.scale_alpha_clamped(lerp_t(t))),
            (Some(a), None) => Some(a.scale_alpha_clamped(lerp_t(1.0 - t))),
            (Some(a), Some(b)) => Some(Color::lerp(a, b, lerp_t(t))),
        };
        let gradient = match (&a.gradient, &b.gradient) {
            (None, None) => None,
            (None, Some(b)) => Some(b.scale(t)),
            (Some(a), None) => Some(a.scale(1.0 - t)),
            (Some(a), Some(b)) => Some(GradientSpec::lerp(a, b, t)),
        };
        let border_radius = match (a.border_radius, b.border_radius) {
            (None, None) => None,
            (None, Some(b)) => Some(b * t),
            (Some(a), None) => Some(a * (1.0 - t)),
            (Some(a), Some(b)) => Some(BorderRadius::lerp(a, b, t)),
        };
        let (shape, background_blend_mode, image) = if t < 0.5 {
            (a.shape, a.background_blend_mode, &a.image)
        } else {
            (b.shape, b.background_blend_mode, &b.image)
        };
        Some(Self {
            color,
            gradient,
            background_blend_mode,
            border: Border::lerp_opt(a.border.as_ref(), b.border.as_ref(), t),
            border_radius,
            box_shadow: BoxShadow::lerp_list(&a.box_shadow, &b.box_shadow, t),
            shape,
            image: image.clone(),
        })
    }

    /// This decoration scaled by `factor`, Flutter's `BoxDecoration.scale`:
    /// what [`lerp`](Self::lerp) uses when the other side is missing.
    ///
    /// The color and every gradient color have their alpha multiplied by
    /// `factor` (clamped to `0.0..=1.0`), the border is
    /// [`Border::scale`]d, the corner radii are multiplied by `factor` and
    /// every shadow is [`BoxShadow::scale`]d. The shape, blend mode and
    /// image stay.
    pub fn scale(&self, factor: f64) -> Self {
        Self {
            color: self.color.map(|c| c.scale_alpha_clamped(lerp_t(factor))),
            gradient: self.gradient.as_ref().map(|g| g.scale(factor)),
            background_blend_mode: self.background_blend_mode,
            border: self.border.map(|b| b.scale(factor)),
            border_radius: self.border_radius.map(|r| r * factor),
            box_shadow: self.box_shadow.iter().map(|s| s.scale(factor)).collect(),
            shape: self.shape,
            image: self.image.clone(),
        }
    }

    /// The space the decoration takes up inside the box: the border's
    /// [`dimensions`](Border::dimensions), or zero with no border.
    pub fn padding(&self) -> EdgeInsets {
        self.border.map_or(EdgeInsets::ZERO, |b| b.dimensions())
    }

    /// Paints the decoration to fill `rect`.
    ///
    /// Ported from Flutter's `_BoxDecorationPainter.paint`: shadows first,
    /// then the background, then the image, then the border. Each shadow and the background
    /// are drawn in the decoration's shape: a rectangle, a rounded rectangle
    /// when there is a non-zero `border_radius`, or a circle centered in the
    /// rectangle whose diameter is its shorter side.
    ///
    /// A shadow is the shape around `rect` moved by its offset and grown by
    /// its spread (the corner radii stay as they are, as in Flutter), filled
    /// with [`BoxShadow::to_paint`]. The background is painted when there is
    /// a color or a gradient, with one paint: the color (opaque black when
    /// only a gradient is given), the gradient resolved against `rect` as
    /// its shader, and the background blend mode.
    ///
    /// The border follows Flutter's `Border.paint`, always inside `rect`:
    ///
    /// - a uniform border on a rectangle is the rectangle deflated by half
    ///   the width, stroked with the full width
    /// - a uniform border with rounded corners is a filled ring: one path
    ///   with the outer rounded rectangle and, wound the other way, the
    ///   inner one deflated by the width. This matches Flutter's
    ///   `drawDRRect` exactly, where a stroke would not when the inner
    ///   corners become square.
    /// - a uniform border on a circle is the circle shrunk by half the width,
    ///   stroked with the full width
    /// - a non-uniform border on a plain rectangle is four filled
    ///   trapezoids with mitered corners
    /// - a non-uniform border with rounded corners or a circle whose visible
    ///   sides share one color is a filled ring with a separate width per
    ///   side, as in Flutter
    /// - a non-uniform border with rounded corners or a circle and more than
    ///   one color is refused by Flutter. Here the mitered trapezoids are
    ///   clipped to the rounded outline.
    ///
    /// A side with [`BorderStyle::None`] or zero width paints nothing and
    /// counts as zero width when the other sides are mitered against it.
    pub fn paint(&self, canvas: &mut Canvas, rect: Rect) {
        self.paint_with_direction(canvas, rect, None);
    }

    /// Like [`paint`](Self::paint), with the text direction a
    /// [`DecorationImage::match_text_direction`] image needs: Flutter's
    /// `BoxPainter.paint` with an `ImageConfiguration`.
    pub fn paint_with_direction(
        &self,
        canvas: &mut Canvas,
        rect: Rect,
        text_direction: Option<TextDirection>,
    ) {
        for shadow in &self.box_shadow {
            self.paint_box(canvas, shadow.bounds(rect), &shadow.to_paint());
        }
        if let Some(paint) = self.background_paint(rect) {
            self.paint_box(canvas, rect, &paint);
        }
        self.paint_image(canvas, rect, text_direction);
        if let Some(border) = &self.border {
            border.paint(canvas, rect, self.shape, self.effective_radius());
        }
    }

    /// Flutter's `_paintBackgroundImage`: the image clipped to a circle or
    /// a rounded rectangle, unclipped in a plain rectangle.
    fn paint_image(&self, canvas: &mut Canvas, rect: Rect, text_direction: Option<TextDirection>) {
        let Some(image) = &self.image else {
            return;
        };
        let clip = match (self.shape, self.effective_radius()) {
            (BoxShape::Rectangle, None) => None,
            _ => Some(self.clip_path(rect)),
        };
        image.paint(canvas, rect, clip.as_ref(), text_direction);
    }

    /// Whether `position`, in the box's local coordinates, hits the
    /// decoration of a box of `size`.
    ///
    /// Respects the shape and the corner radii. Flutter asserts that the
    /// position lies inside the box. Here a position outside it gives
    /// `false`.
    pub fn hit_test(&self, size: Size, position: Offset) -> bool {
        if !size.contains(position) {
            return false;
        }
        match self.shape {
            BoxShape::Rectangle => self.effective_radius().is_none_or(|radius| {
                radius
                    .to_rrect(Rect::from_origin_size(Offset::ZERO, size))
                    .contains(position)
            }),
            BoxShape::Circle => (position - size.center()).distance() <= size.shortest_side() / 2.0,
        }
    }

    /// The outline of the decoration filling `rect`, for clipping children
    /// to it.
    ///
    /// Mirrors Flutter's `BoxDecoration.getClipPath`.
    pub fn clip_path(&self, rect: Rect) -> Path {
        let mut path = Path::new();
        match (self.shape, self.effective_radius()) {
            (BoxShape::Circle, _) => path.add_oval(circle_bounds(rect)),
            (BoxShape::Rectangle, Some(radius)) => path.add_rrect(radius.to_rrect(rect)),
            (BoxShape::Rectangle, None) => path.add_rect(rect),
        };
        path
    }

    /// The paint for the background of a box covering `rect`, Flutter's
    /// `_getBackgroundPaint`, or `None` when there is neither a color nor a
    /// gradient.
    fn background_paint(&self, rect: Rect) -> Option<Paint> {
        if self.color.is_none() && self.gradient.is_none() {
            return None;
        }
        let mut paint = Paint::fill(self.color.unwrap_or(Color::BLACK));
        if let Some(gradient) = &self.gradient {
            paint = paint.with_shader(gradient.resolve(rect));
        }
        if let Some(mode) = self.background_blend_mode {
            paint = paint.with_blend_mode(mode);
        }
        Some(paint)
    }

    /// The corner radii that apply: none for circles and zero radii.
    fn effective_radius(&self) -> Option<BorderRadius> {
        match self.shape {
            BoxShape::Circle => None,
            BoxShape::Rectangle => self.border_radius.filter(|r| !r.is_zero()),
        }
    }

    /// Fills `rect` in the decoration's shape, as Flutter's `_paintBox` does.
    fn paint_box(&self, canvas: &mut Canvas, rect: Rect, paint: &Paint) {
        match (self.shape, self.effective_radius()) {
            (BoxShape::Circle, _) => {
                canvas.draw_circle(rect.center(), rect.size().shortest_side() / 2.0, paint);
            }
            (BoxShape::Rectangle, Some(radius)) => canvas.draw_rrect(radius.to_rrect(rect), paint),
            (BoxShape::Rectangle, None) => canvas.draw_rect(rect, paint),
        }
    }
}

/// Fills the area between `outer` and `outer` deflated by `insets`.
///
/// Matches Flutter's `drawDRRect(outer, inner)`: when the inner shape is
/// empty, the whole outer shape is filled.
fn paint_ring(canvas: &mut Canvas, outer: RRect, insets: EdgeInsets, color: Color) {
    let paint = Paint::fill(color);
    let inner = deflate_rrect(outer, insets);
    if inner.rect.is_empty() {
        canvas.draw_rrect(outer, &paint);
        return;
    }
    let mut path = Path::new();
    path.add_rrect(outer);
    let mut inner_path = Path::new();
    inner_path.add_rrect(inner);
    append_reversed(&mut path, &inner_path);
    canvas.draw_path(&path, &paint);
}

/// Moves each edge of `rrect` inward by its inset and shrinks the corner
/// radii to match, as Flutter's `_deflateRRect` does.
fn deflate_rrect(rrect: RRect, insets: EdgeInsets) -> RRect {
    let shrink = |r: Radius, dx: f64, dy: f64| Radius::elliptical((r.x - dx).max(0.0), (r.y - dy).max(0.0));
    RRect::from_rect_and_corners(
        insets.deflate_rect(rrect.rect),
        shrink(rrect.top_left, insets.left, insets.top),
        shrink(rrect.top_right, insets.right, insets.top),
        shrink(rrect.bottom_right, insets.right, insets.bottom),
        shrink(rrect.bottom_left, insets.left, insets.bottom),
    )
}

/// The square that the circle of a [`BoxShape::Circle`] filling `rect` fits in.
fn circle_bounds(rect: Rect) -> Rect {
    let diameter = rect.size().shortest_side();
    Rect::from_center(rect.center(), diameter, diameter)
}

/// The circle of a [`BoxShape::Circle`] filling `rect`, as a rounded rectangle.
fn circle_rrect(rect: Rect) -> RRect {
    let bounds = circle_bounds(rect);
    RRect::from_rect_and_radius(bounds, Radius::circular(bounds.width() / 2.0))
}

/// Appends every subpath of `src` to `dst`, each traced in the opposite
/// direction.
///
/// Filling with the nonzero rule then cuts a contour wound the other way out
/// of a shape, which is how a ring is built from two contours.
fn append_reversed(dst: &mut Path, src: &Path) {
    let mut start = 0;
    let elements = src.elements();
    for (i, el) in elements.iter().enumerate() {
        if i > start && matches!(el, PathEl::MoveTo(_)) {
            reverse_subpath(dst, &elements[start..i]);
            start = i;
        }
    }
    reverse_subpath(dst, &elements[start..]);
}

/// Appends one subpath, which starts with a `MoveTo`, traced backwards.
fn reverse_subpath(dst: &mut Path, subpath: &[PathEl]) {
    let Some((&PathEl::MoveTo(start), rest)) = subpath.split_first() else {
        return;
    };
    let mut segments = Vec::with_capacity(rest.len());
    let mut current = start;
    for &el in rest {
        match el {
            PathEl::LineTo(end) | PathEl::QuadTo(_, end) | PathEl::CubicTo(_, _, end) => {
                segments.push((current, el));
                current = end;
            }
            PathEl::MoveTo(_) | PathEl::Close => {}
        }
    }
    dst.move_to(current);
    for (from, el) in segments.into_iter().rev() {
        match el {
            PathEl::LineTo(_) => dst.line_to(from),
            PathEl::QuadTo(control, _) => dst.quad_to(control, from),
            PathEl::CubicTo(control1, control2, _) => dst.cubic_to(control2, control1, from),
            PathEl::MoveTo(_) | PathEl::Close => dst,
        };
    }
    if rest.last() == Some(&PathEl::Close) {
        dst.close();
    }
}

/// Flutter's `lerpDouble`: `a * (1 - t) + b * t`.
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

/// Narrows an interpolation factor for [`Color::lerp`], which takes `f32`.
fn lerp_t(t: f64) -> f32 {
    // Interpolation factors are small numbers near 0..=1, where f32 is
    // precise enough for color.
    #[allow(clippy::cast_possible_truncation)]
    let narrow = t as f32;
    narrow
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ColorStop, DrawOp};

    const RECT: Rect = Rect::from_ltwh(0.0, 0.0, 100.0, 50.0);

    fn record(decoration: &BoxDecoration, rect: Rect) -> Vec<DrawOp> {
        let mut canvas = Canvas::new();
        decoration.paint(&mut canvas, rect);
        canvas.finish().ops().to_vec()
    }

    fn pt(x: f64, y: f64) -> Offset {
        Offset::new(x, y)
    }

    fn quad(points: [Offset; 4]) -> Path {
        let mut path = Path::new();
        path.move_to(points[0])
            .line_to(points[1])
            .line_to(points[2])
            .line_to(points[3])
            .close();
        path
    }

    fn fill_path(path: Path, color: Color) -> DrawOp {
        DrawOp::DrawPath {
            path,
            paint: Paint::fill(color),
        }
    }

    /// Twice the signed area of the polygon through the path's on-curve
    /// points. Positive is clockwise on a y-down screen.
    fn winding(path: &Path) -> f64 {
        let points: Vec<Offset> = path
            .elements()
            .iter()
            .filter_map(|el| match *el {
                PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CubicTo(_, _, p) => {
                    Some(p)
                }
                PathEl::Close => None,
            })
            .collect();
        let n = points.len();
        (0..n)
            .map(|i| {
                let a = points[i];
                let b = points[(i + 1) % n];
                a.dx * b.dy - b.dx * a.dy
            })
            .sum()
    }

    fn ring(outer: RRect, inner: RRect) -> Path {
        let mut path = Path::new();
        path.add_rrect(outer);
        let mut inner_path = Path::new();
        inner_path.add_rrect(inner);
        append_reversed(&mut path, &inner_path);
        path
    }

    #[test]
    fn reversing_a_rect_contour() {
        let mut rect = Path::new();
        rect.add_rect(Rect::from_ltrb(0.0, 0.0, 10.0, 20.0));
        let mut reversed = Path::new();
        append_reversed(&mut reversed, &rect);
        assert_eq!(
            reversed.elements(),
            &[
                PathEl::MoveTo(pt(0.0, 20.0)),
                PathEl::LineTo(pt(10.0, 20.0)),
                PathEl::LineTo(pt(10.0, 0.0)),
                PathEl::LineTo(pt(0.0, 0.0)),
                PathEl::Close,
            ]
        );
        assert!(winding(&rect) > 0.0);
        assert!(winding(&reversed) < 0.0);
    }

    #[test]
    fn reversing_curves_swaps_control_points() {
        let mut path = Path::new();
        path.move_to(pt(0.0, 0.0))
            .quad_to(pt(1.0, 1.0), pt(2.0, 0.0))
            .cubic_to(pt(3.0, 1.0), pt(4.0, 2.0), pt(5.0, 0.0));
        path.move_to(pt(9.0, 9.0)).line_to(pt(10.0, 9.0)).close();
        let mut reversed = Path::new();
        append_reversed(&mut reversed, &path);
        assert_eq!(
            reversed.elements(),
            &[
                PathEl::MoveTo(pt(5.0, 0.0)),
                PathEl::CubicTo(pt(4.0, 2.0), pt(3.0, 1.0), pt(2.0, 0.0)),
                PathEl::QuadTo(pt(1.0, 1.0), pt(0.0, 0.0)),
                PathEl::MoveTo(pt(10.0, 9.0)),
                PathEl::LineTo(pt(9.0, 9.0)),
                PathEl::Close,
            ]
        );
    }

    #[test]
    fn reversed_rrect_has_opposite_winding() {
        let rrect = RRect::from_rect_and_radius(RECT, Radius::circular(10.0));
        let mut forward = Path::new();
        forward.add_rrect(rrect);
        let mut reversed = Path::new();
        append_reversed(&mut reversed, &forward);
        assert_eq!(reversed.elements().len(), forward.elements().len());
        assert!((winding(&forward) + winding(&reversed)).abs() < 1e-9);
        assert!(winding(&reversed) < 0.0);
        assert_eq!(reversed.bounds(), RECT);
        // Reversing twice gives the original back.
        let mut twice = Path::new();
        append_reversed(&mut twice, &reversed);
        assert_eq!(twice, forward);
    }

    #[test]
    fn empty_decoration_paints_nothing() {
        assert!(record(&BoxDecoration::new(), RECT).is_empty());
        assert_eq!(BoxDecoration::default(), BoxDecoration::new());
    }

    #[test]
    fn color_only() {
        let d = BoxDecoration::new().with_color(Color::RED);
        assert_eq!(
            record(&d, RECT),
            vec![DrawOp::DrawRect {
                rect: RECT,
                paint: Paint::fill(Color::RED),
            }]
        );
        // A zero radius counts as no radius.
        let zero = d.with_border_radius(BorderRadius::ZERO);
        assert_eq!(
            record(&zero, RECT),
            vec![DrawOp::DrawRect {
                rect: RECT,
                paint: Paint::fill(Color::RED),
            }]
        );
    }

    #[test]
    fn color_with_radius() {
        let d = BoxDecoration::new()
            .with_color(Color::RED)
            .with_border_radius(BorderRadius::circular(8.0));
        assert_eq!(
            record(&d, RECT),
            vec![DrawOp::DrawRRect {
                rrect: RRect::from_rect_and_radius(RECT, Radius::circular(8.0)),
                paint: Paint::fill(Color::RED),
            }]
        );
    }

    #[test]
    fn circle_is_centered_on_shortest_side() {
        let d = BoxDecoration::new()
            .with_color(Color::RED)
            .with_shape(BoxShape::Circle)
            .with_border_radius(BorderRadius::circular(8.0));
        assert_eq!(
            record(&d, RECT),
            vec![DrawOp::DrawOval {
                rect: Rect::from_ltrb(25.0, 0.0, 75.0, 50.0),
                paint: Paint::fill(Color::RED),
            }]
        );
    }

    #[test]
    fn uniform_border_on_rectangle() {
        let d = BoxDecoration::new()
            .with_color(Color::RED)
            .with_border(Border::all(BorderSide::new(Color::BLUE, 4.0)));
        assert_eq!(
            record(&d, RECT),
            vec![
                DrawOp::DrawRect {
                    rect: RECT,
                    paint: Paint::fill(Color::RED),
                },
                DrawOp::DrawRect {
                    rect: Rect::from_ltrb(2.0, 2.0, 98.0, 48.0),
                    paint: Paint::stroke(Color::BLUE, 4.0),
                },
            ]
        );
    }

    #[test]
    fn uniform_border_with_radius_is_a_ring() {
        let d = BoxDecoration::new()
            .with_border(Border::all(BorderSide::new(Color::BLUE, 4.0)))
            .with_border_radius(BorderRadius::circular(10.0));
        let outer = RRect::from_rect_and_radius(RECT, Radius::circular(10.0));
        let inner = RRect::from_rect_and_radius(Rect::from_ltrb(4.0, 4.0, 96.0, 46.0), Radius::circular(6.0));
        let ops = record(&d, RECT);
        assert_eq!(ops, vec![fill_path(ring(outer, inner), Color::BLUE)]);

        // The path is the outer contour clockwise, then the inner one
        // counterclockwise, starting where the inner forward contour ends.
        let DrawOp::DrawPath { path, .. } = &ops[0] else {
            panic!("expected a path");
        };
        let mut outer_path = Path::new();
        outer_path.add_rrect(outer);
        let n = outer_path.elements().len();
        assert_eq!(&path.elements()[..n], outer_path.elements());
        assert_eq!(path.elements()[n], PathEl::MoveTo(pt(10.0, 4.0)));
        // The top-left corner, traced backwards.
        assert!(matches!(path.elements()[n + 1], PathEl::CubicTo(_, _, end) if end == pt(4.0, 10.0)));
        assert_eq!(path.elements()[n + 2], PathEl::LineTo(pt(4.0, 40.0)));
        assert_eq!(path.elements().last(), Some(&PathEl::Close));
    }

    #[test]
    fn ring_with_no_inside_fills_the_outer_shape() {
        let d = BoxDecoration::new()
            .with_border(Border::all(BorderSide::new(Color::BLUE, 30.0)))
            .with_border_radius(BorderRadius::circular(10.0));
        assert_eq!(
            record(&d, RECT),
            vec![DrawOp::DrawRRect {
                rrect: RRect::from_rect_and_radius(RECT, Radius::circular(10.0)),
                paint: Paint::fill(Color::BLUE),
            }]
        );
    }

    #[test]
    fn uniform_border_on_circle() {
        let d = BoxDecoration::new()
            .with_color(Color::RED)
            .with_shape(BoxShape::Circle)
            .with_border(Border::all(BorderSide::new(Color::BLUE, 4.0)));
        assert_eq!(
            record(&d, RECT),
            vec![
                DrawOp::DrawOval {
                    rect: Rect::from_ltrb(25.0, 0.0, 75.0, 50.0),
                    paint: Paint::fill(Color::RED),
                },
                DrawOp::DrawOval {
                    rect: Rect::from_ltrb(27.0, 2.0, 73.0, 48.0),
                    paint: Paint::stroke(Color::BLUE, 4.0),
                },
            ]
        );
    }

    #[test]
    fn non_uniform_border_is_four_mitered_trapezoids() {
        let border = Border {
            top: BorderSide::new(Color::RED, 2.0),
            right: BorderSide::new(Color::GREEN, 4.0),
            bottom: BorderSide::new(Color::BLUE, 6.0),
            left: BorderSide::new(Color::BLACK, 8.0),
        };
        let d = BoxDecoration::new().with_border(border);
        assert_eq!(
            record(&d, RECT),
            vec![
                fill_path(
                    quad([pt(0.0, 0.0), pt(100.0, 0.0), pt(96.0, 2.0), pt(8.0, 2.0)]),
                    Color::RED
                ),
                fill_path(
                    quad([pt(100.0, 0.0), pt(100.0, 50.0), pt(96.0, 44.0), pt(96.0, 2.0)]),
                    Color::GREEN
                ),
                fill_path(
                    quad([pt(100.0, 50.0), pt(0.0, 50.0), pt(8.0, 44.0), pt(96.0, 44.0)]),
                    Color::BLUE
                ),
                fill_path(
                    quad([pt(0.0, 50.0), pt(0.0, 0.0), pt(8.0, 2.0), pt(8.0, 44.0)]),
                    Color::BLACK
                ),
            ]
        );
    }

    #[test]
    fn hidden_sides_paint_nothing_and_do_not_miter() {
        // Only a bottom border, as in a typical underline.
        let d = BoxDecoration::new().with_border(Border::NONE.with_bottom(BorderSide::new(Color::BLUE, 2.0)));
        assert_eq!(
            record(&d, RECT),
            vec![fill_path(
                quad([pt(100.0, 50.0), pt(0.0, 50.0), pt(0.0, 48.0), pt(100.0, 48.0)]),
                Color::BLUE
            )]
        );
        // A side with style None but a width does not paint or miter either.
        let d = BoxDecoration::new().with_border(
            Border::all(BorderSide::new(Color::RED, 5.0).with_style(BorderStyle::None))
                .with_top(BorderSide::new(Color::BLUE, 2.0)),
        );
        assert_eq!(
            record(&d, RECT),
            vec![fill_path(
                quad([pt(0.0, 0.0), pt(100.0, 0.0), pt(100.0, 2.0), pt(0.0, 2.0)]),
                Color::BLUE
            )]
        );
    }

    #[test]
    fn none_style_and_zero_width_paint_nothing() {
        for border in [
            Border::NONE,
            Border::all(BorderSide::new(Color::RED, 0.0)),
            Border::all(BorderSide::new(Color::RED, 3.0).with_style(BorderStyle::None)),
            Border::symmetric(BorderSide::NONE, BorderSide::new(Color::RED, 0.0)),
        ] {
            for shape in [BoxShape::Rectangle, BoxShape::Circle] {
                let d = BoxDecoration::new().with_border(border).with_shape(shape);
                assert!(record(&d, RECT).is_empty(), "{border:?} on {shape:?}");
                let rounded = d.with_border_radius(BorderRadius::circular(5.0));
                assert!(
                    record(&rounded, RECT).is_empty(),
                    "{border:?} on {shape:?}, rounded"
                );
            }
        }
    }

    #[test]
    fn non_uniform_widths_with_radius_and_one_color_is_a_ring() {
        let border =
            Border::all(BorderSide::new(Color::BLUE, 2.0)).with_left(BorderSide::new(Color::BLUE, 6.0));
        let d = BoxDecoration::new()
            .with_border(border)
            .with_border_radius(BorderRadius::circular(10.0));
        let outer = RRect::from_rect_and_radius(RECT, Radius::circular(10.0));
        let inner = RRect::from_rect_and_corners(
            Rect::from_ltrb(6.0, 2.0, 98.0, 48.0),
            Radius::elliptical(4.0, 8.0),
            Radius::circular(8.0),
            Radius::circular(8.0),
            Radius::elliptical(4.0, 8.0),
        );
        assert_eq!(record(&d, RECT), vec![fill_path(ring(outer, inner), Color::BLUE)]);
    }

    #[test]
    fn non_uniform_widths_on_circle_and_one_color_is_a_ring() {
        let border =
            Border::all(BorderSide::new(Color::BLUE, 2.0)).with_top(BorderSide::new(Color::BLUE, 4.0));
        let d = BoxDecoration::new()
            .with_border(border)
            .with_shape(BoxShape::Circle);
        let square = Rect::from_ltrb(25.0, 0.0, 75.0, 50.0);
        let outer = RRect::from_rect_and_radius(square, Radius::circular(25.0));
        let inner = RRect::from_rect_and_corners(
            Rect::from_ltrb(27.0, 4.0, 73.0, 48.0),
            Radius::elliptical(23.0, 21.0),
            Radius::elliptical(23.0, 21.0),
            Radius::circular(23.0),
            Radius::circular(23.0),
        );
        assert_eq!(record(&d, RECT), vec![fill_path(ring(outer, inner), Color::BLUE)]);
    }

    #[test]
    fn mixed_colors_with_radius_are_clipped_trapezoids() {
        let border =
            Border::all(BorderSide::new(Color::BLUE, 2.0)).with_top(BorderSide::new(Color::RED, 2.0));
        let d = BoxDecoration::new()
            .with_border(border)
            .with_border_radius(BorderRadius::circular(10.0));
        let ops = record(&d, RECT);
        assert_eq!(ops.len(), 7);
        assert_eq!(ops[0], DrawOp::Save);
        assert_eq!(
            ops[1],
            DrawOp::ClipRRect(RRect::from_rect_and_radius(RECT, Radius::circular(10.0)))
        );
        assert_eq!(
            ops[2],
            fill_path(
                quad([pt(0.0, 0.0), pt(100.0, 0.0), pt(98.0, 2.0), pt(2.0, 2.0)]),
                Color::RED
            )
        );
        assert!(ops[3..6].iter().all(|op| matches!(op, DrawOp::DrawPath { .. })));
        assert_eq!(ops[6], DrawOp::Restore);

        // On a circle the clip is the circle's path and the sides are
        // mitered on its bounding square.
        let circle = BoxDecoration::new()
            .with_border(border)
            .with_shape(BoxShape::Circle);
        let ops = record(&circle, RECT);
        let mut clip = Path::new();
        clip.add_oval(Rect::from_ltrb(25.0, 0.0, 75.0, 50.0));
        assert_eq!(ops[1], DrawOp::ClipPath(clip));
        assert_eq!(
            ops[2],
            fill_path(
                quad([pt(25.0, 0.0), pt(75.0, 0.0), pt(73.0, 2.0), pt(27.0, 2.0)]),
                Color::RED
            )
        );
    }

    #[test]
    fn shadows_paint_before_background() {
        let hard = BoxShadow::new(Color::BLACK.with_alpha(0.5), Offset::new(2.0, 3.0), 0.0, 1.0);
        let soft = BoxShadow::new(Color::BLACK.with_alpha(0.5), Offset::ZERO, 4.0, 0.0);
        let d = BoxDecoration::new()
            .with_color(Color::WHITE)
            .with_shadow(hard)
            .with_shadow(soft);
        assert_eq!(
            record(&d, RECT),
            vec![
                // No blur: offset and spread, no mask blur.
                DrawOp::DrawRect {
                    rect: Rect::from_ltrb(1.0, 2.0, 103.0, 54.0),
                    paint: Paint::fill(Color::BLACK.with_alpha(0.5)),
                },
                // Blur radius 4: the box itself, blurred by Flutter's sigma.
                DrawOp::DrawRect {
                    rect: RECT,
                    paint: Paint::fill(Color::BLACK.with_alpha(0.5)).with_mask_blur(4.0 * 0.57735 + 0.5),
                },
                DrawOp::DrawRect {
                    rect: RECT,
                    paint: Paint::fill(Color::WHITE),
                },
            ]
        );
    }

    #[test]
    fn shadows_follow_the_shape() {
        let shadow = BoxShadow::new(Color::BLACK, Offset::new(0.0, 4.0), 0.0, 2.0);
        let rounded = BoxDecoration::new()
            .with_box_shadow(vec![shadow])
            .with_border_radius(BorderRadius::circular(8.0));
        assert_eq!(
            record(&rounded, RECT),
            vec![DrawOp::DrawRRect {
                rrect: RRect::from_rect_and_radius(
                    Rect::from_ltrb(-2.0, 2.0, 102.0, 56.0),
                    Radius::circular(8.0)
                ),
                paint: Paint::fill(Color::BLACK),
            }]
        );
        let circle = BoxDecoration::new()
            .with_box_shadow(vec![shadow])
            .with_shape(BoxShape::Circle);
        assert_eq!(
            record(&circle, RECT),
            vec![DrawOp::DrawOval {
                rect: Rect::from_ltrb(23.0, 2.0, 77.0, 56.0),
                paint: Paint::fill(Color::BLACK),
            }]
        );
    }

    #[test]
    fn blurred_shadows_follow_rrect_and_circle() {
        let shadow = BoxShadow::new(Color::BLACK, Offset::new(3.0, 4.0), 10.0, 2.0);
        let blurred = Paint::fill(Color::BLACK).with_mask_blur(10.0 * 0.57735 + 0.5);
        let rounded = BoxDecoration::new()
            .with_shadow(shadow)
            .with_border_radius(BorderRadius::circular(8.0));
        assert_eq!(
            record(&rounded, RECT),
            vec![DrawOp::DrawRRect {
                rrect: RRect::from_rect_and_radius(
                    Rect::from_ltrb(1.0, 2.0, 105.0, 56.0),
                    Radius::circular(8.0)
                ),
                paint: blurred.clone(),
            }]
        );
        let circle = BoxDecoration::new()
            .with_shadow(shadow)
            .with_shape(BoxShape::Circle);
        assert_eq!(
            record(&circle, RECT),
            vec![DrawOp::DrawOval {
                rect: Rect::from_ltrb(26.0, 2.0, 80.0, 56.0),
                paint: blurred,
            }]
        );
    }

    #[test]
    fn box_shadow_paint() {
        assert_eq!(BoxShadow::default().to_paint(), Paint::fill(Color::BLACK));
        let soft = BoxShadow::new(Color::RED, Offset::ZERO, 2.0, 0.0);
        assert_eq!(
            soft.to_paint(),
            Paint::fill(Color::RED).with_mask_blur(2.0 * 0.57735 + 0.5)
        );
    }

    #[test]
    fn gradient_background_is_one_paint() {
        let spec = GradientSpec::linear(
            molt_core::Alignment::TOP_CENTER,
            molt_core::Alignment::BOTTOM_CENTER,
            &[Color::RED, Color::BLUE],
        );
        let d = BoxDecoration::new().with_gradient(spec.clone());
        assert_eq!(
            record(&d, RECT),
            vec![DrawOp::DrawRect {
                rect: RECT,
                paint: Paint::fill(Color::BLACK).with_shader(spec.resolve(RECT)),
            }]
        );
        // The color's alpha stays, the blend mode applies, and the gradient
        // is resolved against the circle's box, not the circle.
        let d = BoxDecoration::new()
            .with_color(Color::WHITE.with_alpha(0.5))
            .with_gradient(spec.clone())
            .with_background_blend_mode(BlendMode::Multiply)
            .with_shape(BoxShape::Circle);
        assert_eq!(
            record(&d, RECT),
            vec![DrawOp::DrawOval {
                rect: Rect::from_ltrb(25.0, 0.0, 75.0, 50.0),
                paint: Paint::fill(Color::WHITE.with_alpha(0.5))
                    .with_shader(spec.resolve(RECT))
                    .with_blend_mode(BlendMode::Multiply),
            }]
        );
        // A blend mode alone paints nothing without a color or gradient.
        let nothing = BoxDecoration::new().with_background_blend_mode(BlendMode::Multiply);
        assert!(record(&nothing, RECT).is_empty());
        let colored = nothing.with_color(Color::RED);
        assert_eq!(
            record(&colored, RECT),
            vec![DrawOp::DrawRect {
                rect: RECT,
                paint: Paint::fill(Color::RED).with_blend_mode(BlendMode::Multiply),
            }]
        );
    }

    #[test]
    fn hit_test_circle() {
        let d = BoxDecoration::new().with_shape(BoxShape::Circle);
        let size = Size::new(100.0, 50.0);
        assert!(d.hit_test(size, pt(50.0, 25.0)));
        assert!(d.hit_test(size, pt(26.0, 25.0)));
        assert!(d.hit_test(size, pt(50.0, 0.0)));
        assert!(!d.hit_test(size, pt(10.0, 25.0)));
        assert!(!d.hit_test(size, pt(30.0, 5.0)));
        assert!(!d.hit_test(size, pt(150.0, 25.0)));
    }

    #[test]
    fn hit_test_rounded_corners() {
        let size = Size::new(100.0, 50.0);
        let square = BoxDecoration::new();
        assert!(square.hit_test(size, pt(0.5, 0.5)));
        assert!(!square.hit_test(size, pt(-1.0, 10.0)));

        let rounded = BoxDecoration::new().with_border_radius(BorderRadius::circular(20.0));
        assert!(rounded.hit_test(size, pt(50.0, 25.0)));
        assert!(rounded.hit_test(size, pt(50.0, 0.5)));
        assert!(!rounded.hit_test(size, pt(1.0, 1.0)));
        assert!(!rounded.hit_test(size, pt(99.0, 49.0)));
        assert!(rounded.hit_test(size, pt(8.0, 8.0)));

        // Only the rounded corner is excluded.
        let one = BoxDecoration::new()
            .with_border_radius(BorderRadius::ZERO.with_top_right(Radius::circular(20.0)));
        assert!(one.hit_test(size, pt(1.0, 1.0)));
        assert!(!one.hit_test(size, pt(99.0, 1.0)));
    }

    #[test]
    fn padding_is_border_dimensions() {
        assert_eq!(BoxDecoration::new().padding(), EdgeInsets::ZERO);
        let border = Border::symmetric(BorderSide::new(Color::RED, 3.0), BorderSide::new(Color::RED, 1.0));
        assert_eq!(border.left, border.right);
        assert_eq!(border.top, border.bottom);
        let d = BoxDecoration::new().with_border(border);
        assert_eq!(d.padding(), EdgeInsets::ltrb(3.0, 1.0, 3.0, 1.0));
        assert_eq!(
            Border::all(BorderSide::new(Color::RED, 2.0)).dimensions(),
            EdgeInsets::all(2.0)
        );
    }

    #[test]
    fn border_uniformity() {
        assert!(Border::NONE.is_uniform());
        assert!(Border::all(BorderSide::default()).is_uniform());
        assert!(
            !Border::all(BorderSide::default())
                .with_top(BorderSide::NONE)
                .is_uniform()
        );
        assert!(
            !Border::all(BorderSide::default())
                .with_right(BorderSide::new(Color::RED, 1.0))
                .is_uniform()
        );
        assert_eq!(Border::default(), Border::NONE);
        assert_eq!(BorderSide::default(), BorderSide::new(Color::BLACK, 1.0));
    }

    #[test]
    fn border_side_lerp() {
        let a = BorderSide::new(Color::BLACK, 2.0);
        let b = BorderSide::new(Color::WHITE, 4.0);
        assert_eq!(BorderSide::lerp(a, b, 0.0), a);
        assert_eq!(BorderSide::lerp(a, b, 1.0), b);
        let mid = BorderSide::lerp(a, b, 0.5);
        assert_eq!(mid.width, 3.0);
        assert_eq!(mid.style, BorderStyle::Solid);
        assert_eq!(mid.color.to_rgba8(), [128, 128, 128, 255]);

        // Fading out to a hidden side keeps it solid with a fading color.
        let fade = BorderSide::lerp(a, BorderSide::NONE, 0.5);
        assert_eq!(fade.style, BorderStyle::Solid);
        assert_eq!(fade.width, 1.0);
        assert_eq!(fade.color.to_rgba8(), [0, 0, 0, 128]);

        // A negative width gives no side.
        let neg = BorderSide::lerp(a, BorderSide::new(Color::BLACK, -10.0), 0.5);
        assert_eq!(neg, BorderSide::NONE);

        let border = Border::lerp(&Border::all(a), &Border::all(b), 0.5);
        assert_eq!(border, Border::all(mid));
    }

    #[test]
    fn border_side_lerp_extrapolates_and_scales() {
        let a = BorderSide::new(Color::BLACK, 2.0);
        let b = BorderSide::new(Color::WHITE, 4.0);
        // t = 1.5: width 2 * -0.5 + 4 * 1.5 = 5. The color runs past white
        // (components are not clamped), the alpha stays 1.
        let far = BorderSide::lerp(a, b, 1.5);
        assert_eq!(far.width, 5.0);
        assert_eq!(far.style, BorderStyle::Solid);
        assert_eq!((far.color.r, far.color.a), (1.5, 1.0));
        // t = -2: width 2 * 3 + 4 * -2 = -2, below zero, so no side.
        assert_eq!(BorderSide::lerp(a, b, -2.0), BorderSide::NONE);
        // From a hidden side: the hidden side's color fades in, from
        // transparent black, and the result is solid.
        let hidden = BorderSide::new(Color::RED, 0.0).with_style(BorderStyle::None);
        let from_hidden = BorderSide::lerp(hidden, BorderSide::new(Color::RED, 4.0), 0.25);
        assert_eq!(from_hidden.width, 1.0);
        assert_eq!(from_hidden.style, BorderStyle::Solid);
        assert_eq!(from_hidden.color, Color::new(1.0, 0.0, 0.0, 0.25));
        // Two hidden sides stay hidden.
        assert_eq!(
            BorderSide::lerp(hidden, hidden.with_style(BorderStyle::None), 0.5).style,
            BorderStyle::None
        );

        assert_eq!(a.scale(0.5), BorderSide::new(Color::BLACK, 1.0));
        assert_eq!(a.scale(2.0), BorderSide::new(Color::BLACK, 4.0));
        assert_eq!(
            a.scale(0.0),
            BorderSide::new(Color::BLACK, 0.0).with_style(BorderStyle::None)
        );
        assert_eq!(
            a.scale(-1.0),
            BorderSide::new(Color::BLACK, 0.0).with_style(BorderStyle::None)
        );
        assert_eq!(
            Border::all(a).with_top(b).scale(0.5),
            Border::all(BorderSide::new(Color::BLACK, 1.0)).with_top(BorderSide::new(Color::WHITE, 2.0))
        );
        let ab = Border::lerp(&Border::all(a), &Border::all(b).with_left(a), 0.5);
        assert_eq!(ab.left, a);
        assert_eq!(ab.top.width, 3.0);
    }

    #[test]
    fn box_shadow_lerp_and_scale() {
        let a = BoxShadow::new(Color::BLACK, Offset::new(2.0, 4.0), 8.0, 2.0);
        let b = BoxShadow::new(Color::WHITE, Offset::new(6.0, 0.0), 4.0, -2.0);
        assert_eq!(BoxShadow::lerp(&a, &b, 0.0), a);
        assert_eq!(BoxShadow::lerp(&a, &b, 1.0), b);
        let mid = BoxShadow::lerp(&a, &b, 0.5);
        assert_eq!(mid.offset, Offset::new(4.0, 2.0));
        assert_eq!((mid.blur_radius, mid.spread_radius), (6.0, 0.0));
        assert_eq!(mid.color, Color::new(0.5, 0.5, 0.5, 1.0));
        // Extrapolated, t = 3: blur 8 * -2 + 4 * 3 = -4, not clamped.
        let far = BoxShadow::lerp(&a, &b, 3.0);
        assert_eq!(far.offset, Offset::new(14.0, -8.0));
        assert_eq!((far.blur_radius, far.spread_radius), (-4.0, -10.0));

        // Scaling shrinks the shadow but keeps its color.
        assert_eq!(
            a.scale(0.25),
            BoxShadow::new(Color::BLACK, Offset::new(0.5, 1.0), 2.0, 0.5)
        );
    }

    #[test]
    fn box_shadow_lists_of_different_lengths() {
        let s1 = BoxShadow::new(Color::BLACK, Offset::new(0.0, 4.0), 8.0, 0.0);
        let s2 = BoxShadow::new(Color::RED, Offset::new(4.0, 4.0), 4.0, 4.0);
        let s3 = BoxShadow::new(Color::WHITE, Offset::new(0.0, 0.0), 0.0, 8.0);
        // a longer: the extra shadow of a shrinks by 1 - t = 0.75.
        assert_eq!(
            BoxShadow::lerp_list(&[s1, s2], &[s3], 0.25),
            vec![
                BoxShadow::new(Color::new(0.25, 0.25, 0.25, 1.0), Offset::new(0.0, 3.0), 6.0, 2.0),
                BoxShadow::new(Color::RED, Offset::new(3.0, 3.0), 3.0, 3.0),
            ]
        );
        // b longer: the extra shadow of b grows by t = 0.25.
        assert_eq!(
            BoxShadow::lerp_list(&[s3], &[s3, s2], 0.25),
            vec![s3, BoxShadow::new(Color::RED, Offset::new(1.0, 1.0), 1.0, 1.0)]
        );
        // From nothing.
        assert_eq!(
            BoxShadow::lerp_list(&[], &[s2], 0.5),
            vec![BoxShadow::new(Color::RED, Offset::new(2.0, 2.0), 2.0, 2.0)]
        );
        assert_eq!(BoxShadow::lerp_list(&[s1], &[], 1.0), vec![s1.scale(0.0)]);
        assert!(BoxShadow::lerp_list(&[], &[], 0.5).is_empty());
    }

    #[test]
    fn box_decoration_lerp_with_one_side_missing() {
        let spec = GradientSpec::linear(
            molt_core::Alignment::TOP_CENTER,
            molt_core::Alignment::BOTTOM_CENTER,
            &[Color::RED, Color::BLUE],
        );
        let d = BoxDecoration::new()
            .with_color(Color::RED)
            .with_gradient(spec.clone())
            .with_border(Border::all(BorderSide::new(Color::BLUE, 4.0)))
            .with_border_radius(BorderRadius::circular(8.0))
            .with_shadow(BoxShadow::new(Color::BLACK, Offset::new(2.0, 4.0), 6.0, 1.0))
            .with_shape(BoxShape::Rectangle);
        assert_eq!(BoxDecoration::lerp(None, None, 0.5), None);
        // a missing, t = 0.75: b scaled by 0.75.
        let expected = BoxDecoration::new()
            .with_color(Color::new(1.0, 0.0, 0.0, 0.75))
            .with_gradient(spec.clone().with_stops(vec![
                ColorStop::new(0.0, Color::new(1.0, 0.0, 0.0, 0.75)),
                ColorStop::new(1.0, Color::new(0.0, 0.0, 1.0, 0.75)),
            ]))
            .with_border(Border::all(BorderSide::new(Color::BLUE, 3.0)))
            .with_border_radius(BorderRadius::circular(6.0))
            .with_shadow(BoxShadow::new(Color::BLACK, Offset::new(1.5, 3.0), 4.5, 0.75));
        assert_eq!(BoxDecoration::lerp(None, Some(&d), 0.75), Some(expected.clone()));
        // b missing, t = 0.25: a scaled by 1 - 0.25, the same thing.
        assert_eq!(BoxDecoration::lerp(Some(&d), None, 0.25), Some(expected));
        // Scaled all the way down, the border is hidden and the color clear.
        let gone = BoxDecoration::lerp(Some(&d), None, 1.0).expect("a decoration");
        assert_eq!(gone.color, Some(Color::new(1.0, 0.0, 0.0, 0.0)));
        assert_eq!(gone.border.map(|b| b.top.style), Some(BorderStyle::None));
        assert_eq!(gone.border_radius, Some(BorderRadius::ZERO));
        assert_eq!(gone.box_shadow[0].blur_radius, 0.0);
        // The shape is kept.
        let circle = BoxDecoration::new()
            .with_color(Color::RED)
            .with_shape(BoxShape::Circle);
        assert_eq!(
            BoxDecoration::lerp(Some(&circle), None, 0.5).map(|d| d.shape),
            Some(BoxShape::Circle)
        );
    }

    #[test]
    fn box_decoration_lerp_field_by_field() {
        let a = BoxDecoration::new()
            .with_border_radius(BorderRadius::circular(4.0))
            .with_shadow(BoxShadow::new(Color::BLACK, Offset::new(0.0, 4.0), 4.0, 0.0))
            .with_background_blend_mode(BlendMode::Multiply);
        let b = BoxDecoration::new()
            .with_color(Color::WHITE)
            .with_border(Border::all(BorderSide::new(Color::RED, 2.0)))
            .with_shape(BoxShape::Circle);
        assert_eq!(BoxDecoration::lerp(Some(&a), Some(&b), 0.0), Some(a.clone()));
        assert_eq!(BoxDecoration::lerp(Some(&a), Some(&b), 1.0), Some(b.clone()));
        let mid = BoxDecoration::lerp(Some(&a), Some(&b), 0.5).expect("a decoration");
        // The missing color fades in by alpha.
        assert_eq!(mid.color, Some(Color::new(1.0, 1.0, 1.0, 0.5)));
        // The missing border is b's scaled by t.
        assert_eq!(mid.border, Some(Border::all(BorderSide::new(Color::RED, 1.0))));
        // The missing radius is a's times 1 - t.
        assert_eq!(mid.border_radius, Some(BorderRadius::circular(2.0)));
        // a's extra shadow shrinks by 1 - t.
        assert_eq!(
            mid.box_shadow,
            vec![BoxShadow::new(Color::BLACK, Offset::new(0.0, 2.0), 2.0, 0.0)]
        );
        // Shape and blend mode switch at one half.
        assert_eq!((mid.shape, mid.background_blend_mode), (BoxShape::Circle, None));
        let early = BoxDecoration::lerp(Some(&a), Some(&b), 0.25).expect("a decoration");
        assert_eq!(
            (early.shape, early.background_blend_mode),
            (BoxShape::Rectangle, Some(BlendMode::Multiply))
        );
        assert_eq!(early.color, Some(Color::new(1.0, 1.0, 1.0, 0.25)));
        // Extrapolating past b: t = 1.5 grows b's border to 3 and keeps the
        // color's alpha at 1.
        let far = BoxDecoration::lerp(Some(&a), Some(&b), 1.5).expect("a decoration");
        assert_eq!(far.border, Some(Border::all(BorderSide::new(Color::RED, 3.0))));
        assert_eq!(far.color, Some(Color::WHITE));
        assert_eq!(far.border_radius, Some(BorderRadius::circular(-2.0)));
    }

    #[test]
    fn box_shadow_helpers() {
        let s = BoxShadow::new(Color::BLACK, Offset::new(1.0, 2.0), 10.0, 3.0);
        assert_eq!(s.blur_sigma(), 10.0 * 0.57735 + 0.5);
        assert_eq!(BoxShadow::default().blur_sigma(), 0.0);
        assert_eq!(
            s.bounds(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)),
            Rect::from_ltrb(-2.0, -1.0, 14.0, 15.0)
        );
        let other = BoxShadow::new(Color::BLACK, Offset::new(3.0, 4.0), 20.0, 5.0);
        assert_eq!(
            BoxShadow::lerp(&s, &other, 0.5),
            BoxShadow::new(Color::BLACK, Offset::new(2.0, 3.0), 15.0, 4.0)
        );
    }

    #[test]
    fn clip_path_matches_shape() {
        let mut plain = Path::new();
        plain.add_rect(RECT);
        assert_eq!(BoxDecoration::new().clip_path(RECT), plain);

        let mut rounded = Path::new();
        rounded.add_rrect(RRect::from_rect_and_radius(RECT, Radius::circular(5.0)));
        assert_eq!(
            BoxDecoration::new()
                .with_border_radius(BorderRadius::circular(5.0))
                .clip_path(RECT),
            rounded
        );

        let mut oval = Path::new();
        oval.add_oval(Rect::from_ltrb(25.0, 0.0, 75.0, 50.0));
        assert_eq!(
            BoxDecoration::new().with_shape(BoxShape::Circle).clip_path(RECT),
            oval
        );
    }
}
