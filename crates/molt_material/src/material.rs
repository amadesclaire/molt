//! Material surfaces. Flutter's `Material`, `ElevationOverlay` and the
//! physical shape it paints.

use molt_core::{BorderRadius, BoxConstraints, Clip, Color, Offset, Rect, Size};
use molt_paint::{BorderSide, Canvas, Paint};
use molt_render::objects::proxy;
use molt_render::{BaselineCtx, HitTestCtx, IntrinsicCtx, LayoutCtx, PaintCtx, RenderObject, TextBaseline};
use molt_text::TextStyle;
use molt_widgets::{
    BuildCx, Children, DefaultTextStyle, IntoWidget, RenderMut, RenderObjectWidget, SizedBox,
    StatelessWidget, Widget,
};

use crate::shape::MaterialShape;
use crate::theme::Theme;

/// What kind of surface a [`Material`] is. Flutter's `MaterialType`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaterialType {
    /// A rectangle in the theme's canvas color.
    #[default]
    Canvas,
    /// A rounded card in the theme's card color.
    Card,
    /// A circle, for floating action buttons.
    Circle,
    /// A rounded rectangle for buttons.
    Button,
    /// No surface at all: only the text style and the shape for ink.
    Transparency,
}

/// `foreground` composited over `background`. Flutter's
/// `Color.alphaBlend`.
pub fn alpha_blend(foreground: Color, background: Color) -> Color {
    let alpha = foreground.a;
    if alpha <= 0.0 {
        return background;
    }
    let inv = 1.0 - alpha;
    let back_alpha = background.a;
    if back_alpha >= 1.0 {
        Color::new(
            alpha * foreground.r + inv * background.r,
            alpha * foreground.g + inv * background.g,
            alpha * foreground.b + inv * background.b,
            1.0,
        )
    } else {
        let back = back_alpha * inv;
        let out = alpha + back;
        Color::new(
            (foreground.r * alpha + background.r * back) / out,
            (foreground.g * alpha + background.g * back) / out,
            (foreground.b * alpha + background.b * back) / out,
            out,
        )
    }
}

/// Opacity of the surface tint at each elevation, Flutter's
/// `_surfaceTintElevationOpacities`.
const TINT_OPACITIES: [(f64, f64); 6] = [
    (0.0, 0.0),
    (1.0, 0.05),
    (3.0, 0.08),
    (6.0, 0.11),
    (8.0, 0.12),
    (12.0, 0.14),
];

/// The opacity of the surface tint at `elevation`, interpolated between the
/// Material 3 levels.
pub fn surface_tint_opacity(elevation: f64) -> f64 {
    if elevation <= 0.0 {
        return 0.0;
    }
    for pair in TINT_OPACITIES.windows(2) {
        let ((e0, o0), (e1, o1)) = (pair[0], pair[1]);
        if elevation < e1 {
            return o0 + (o1 - o0) * (elevation - e0) / (e1 - e0);
        }
    }
    TINT_OPACITIES[TINT_OPACITIES.len() - 1].1
}

/// `color` tinted with `tint` for `elevation`. Flutter's
/// `ElevationOverlay.applySurfaceTint`.
pub fn apply_surface_tint(color: Color, tint: Option<Color>, elevation: f64) -> Color {
    match tint {
        Some(tint) if tint.a > 0.0 && color.a > 0.0 => {
            #[allow(clippy::cast_possible_truncation)]
            let opacity = surface_tint_opacity(elevation) as f32;
            alpha_blend(tint.scale_alpha(opacity), color)
        }
        _ => color,
    }
}

/// Paints a shape with an elevation shadow, a fill and an outline, clips
/// its child to the shape and absorbs hits inside it. The render object
/// behind [`Material`], like Flutter's `RenderPhysicalShape` plus the
/// border painter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderMaterialShape {
    /// The outline.
    pub shape: MaterialShape,
    /// The outline stroke, drawn inside the shape on top of the child.
    pub side: Option<BorderSide>,
    /// The fill.
    pub color: Color,
    /// The shadow color.
    pub shadow_color: Color,
    /// The elevation, which sets the shadow.
    pub elevation: f64,
    /// Whether and how the child is clipped to the shape.
    pub clip_behavior: Clip,
}

impl RenderMaterialShape {
    fn paint_shape(&self, canvas: &mut Canvas, rect: Rect, paint: &Paint) {
        match self.shape.rrect(rect) {
            Some(rounded) => canvas.draw_rrect(rounded, paint),
            None => canvas.draw_oval(MaterialShape::circle(rect), paint),
        }
    }
}

/// Paints the shadow of `shape` in `rect` lifted to `elevation`: the
/// ambient and spot layers of [`molt_paint::shadow_layers`], each drawn as
/// the shape itself (rounded rectangle or oval) with a Gaussian mask blur.
///
/// `Canvas::draw_shadow` would do, but the vello backend draws its layers
/// as blurred rectangles of the path bounds, which shows square corners
/// around rounded and circular shapes at small elevations.
pub fn paint_shape_shadow(
    canvas: &mut Canvas,
    shape: MaterialShape,
    rect: Rect,
    color: Color,
    elevation: f64,
) {
    for layer in molt_paint::shadow_layers(rect, color, elevation) {
        let paint = Paint::fill(layer.color).with_mask_blur(layer.sigma);
        match shape.rrect(layer.rect) {
            Some(rounded) => canvas.draw_rrect(rounded, &paint),
            None => canvas.draw_oval(MaterialShape::circle(layer.rect), &paint),
        }
    }
}

impl RenderObject for RenderMaterialShape {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy::proxy_layout(ctx, constraints)
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let rect = Rect::from_origin_size(offset, ctx.size());
        let canvas = ctx.canvas();
        if self.elevation > 0.0 && self.shadow_color.a > 0.0 {
            paint_shape_shadow(canvas, self.shape, rect, self.shadow_color, self.elevation);
        }
        if self.color.a > 0.0 {
            self.paint_shape(canvas, rect, &Paint::fill(self.color));
        }
        if self.clip_behavior.clips() {
            canvas.save();
            match self.shape.rrect(rect) {
                Some(rounded) => canvas.clip_rrect(rounded),
                None => canvas.clip_path(&self.shape.path(rect)),
            }
            ctx.paint_children(offset);
            ctx.canvas().restore();
        } else {
            ctx.paint_children(offset);
        }
        if let Some(side) = self.side
            && side.is_visible()
        {
            let inner = rect.deflate(side.width / 2.0);
            let shape = match self.shape {
                MaterialShape::RoundedRectangle(r) => {
                    MaterialShape::RoundedRectangle(deflate_radius(r, side.width / 2.0))
                }
                other => other,
            };
            let paint = Paint::stroke(side.color, side.width);
            match shape.rrect(inner) {
                Some(rounded) => ctx.canvas().draw_rrect(rounded, &paint),
                None => ctx.canvas().draw_oval(MaterialShape::circle(inner), &paint),
            }
        }
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        if !self.shape.contains(ctx.size(), position) {
            return false;
        }
        let hit = ctx.hit_test_children(position) || self.hit_test_self(position);
        if hit {
            ctx.add_self(position);
        }
        hit
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
        true
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        proxy::proxy_min_intrinsic_width(ctx, height)
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        proxy::proxy_max_intrinsic_width(ctx, height)
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        proxy::proxy_min_intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        proxy::proxy_max_intrinsic_height(ctx, width)
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        proxy::proxy_dry_layout(ctx, constraints)
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        proxy::proxy_baseline(ctx, baseline)
    }

    fn debug_name(&self) -> &'static str {
        "RenderMaterialShape"
    }
}

fn deflate_radius(r: BorderRadius, delta: f64) -> BorderRadius {
    let d = |radius: molt_core::Radius| {
        molt_core::Radius::elliptical((radius.x - delta).max(0.0), (radius.y - delta).max(0.0))
    };
    BorderRadius::only(d(r.top_left), d(r.top_right), d(r.bottom_right), d(r.bottom_left))
}

/// The widget for [`RenderMaterialShape`].
#[derive(Clone, Debug)]
pub struct MaterialShapeBox {
    /// The render object's configuration.
    pub config: RenderMaterialShape,
    /// The child.
    pub child: Option<Widget>,
}

impl RenderObjectWidget for MaterialShapeBox {
    type Render = RenderMaterialShape;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderMaterialShape {
        self.config
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderMaterialShape>) {
        let new = self.config;
        render.paint_if(|r| *r != new, |r| *r = new);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// A piece of Material: a shaped surface with a color, an elevation shadow,
/// an optional outline and a default text style. Flutter's `Material`.
///
/// Ink ([`InkWell`](crate::InkWell)) draws itself rather than on the
/// nearest `Material`, so a `Material` holds no ink features. Changes of
/// elevation and color are not animated (Flutter animates them over
/// 200 ms).
#[derive(Clone, Debug, Default)]
pub struct Material {
    /// The kind of surface, which picks defaults.
    pub kind: MaterialType,
    /// Fill; per kind when unset (canvas: the theme's canvas color, card:
    /// `surface`, others: transparent).
    pub color: Option<Color>,
    /// Tint mixed into the color by elevation, `None` for no tint (the
    /// Material 3 default since Flutter 3.22).
    pub surface_tint_color: Option<Color>,
    /// Shadow color; the theme's when unset.
    pub shadow_color: Option<Color>,
    /// Elevation in logical pixels.
    pub elevation: f64,
    /// Outline shape; per kind when unset.
    pub shape: Option<MaterialShape>,
    /// Corner radius for the default rectangle shapes, when `shape` is
    /// unset.
    pub border_radius: Option<BorderRadius>,
    /// Outline stroke.
    pub side: Option<BorderSide>,
    /// Whether the child is clipped to the shape.
    pub clip_behavior: Clip,
    /// Default text style of the child; the theme's `body_medium` when
    /// unset.
    pub text_style: Option<TextStyle>,
    /// The child.
    pub child: Option<Widget>,
}

impl Material {
    /// A canvas Material.
    pub fn new() -> Self {
        Self::default()
    }

    /// A Material of `kind`.
    pub fn of_type(kind: MaterialType) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }

    /// Sets the color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Sets the surface tint color.
    pub fn surface_tint_color(mut self, color: Color) -> Self {
        self.surface_tint_color = Some(color);
        self
    }

    /// Sets the shadow color.
    pub fn shadow_color(mut self, color: Color) -> Self {
        self.shadow_color = Some(color);
        self
    }

    /// Sets the elevation.
    pub fn elevation(mut self, elevation: f64) -> Self {
        self.elevation = elevation;
        self
    }

    /// Sets the shape.
    pub fn shape(mut self, shape: MaterialShape) -> Self {
        self.shape = Some(shape);
        self
    }

    /// Sets the corner radius of the default shape.
    pub fn border_radius(mut self, radius: BorderRadius) -> Self {
        self.border_radius = Some(radius);
        self
    }

    /// Sets the outline stroke.
    pub fn side(mut self, side: BorderSide) -> Self {
        self.side = Some(side);
        self
    }

    /// Sets the clip behavior.
    pub fn clip_behavior(mut self, clip: Clip) -> Self {
        self.clip_behavior = clip;
        self
    }

    /// Sets the default text style.
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.text_style = Some(style);
        self
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    /// The shape in effect.
    pub fn effective_shape(&self) -> MaterialShape {
        if let Some(shape) = self.shape {
            return shape;
        }
        match self.kind {
            MaterialType::Circle => MaterialShape::Circle,
            MaterialType::Card | MaterialType::Button => {
                MaterialShape::RoundedRectangle(self.border_radius.unwrap_or(BorderRadius::circular(2.0)))
            }
            MaterialType::Canvas | MaterialType::Transparency => match self.border_radius {
                Some(r) => MaterialShape::RoundedRectangle(r),
                None => MaterialShape::Rectangle,
            },
        }
    }
}

impl StatelessWidget for Material {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let style = self
            .text_style
            .clone()
            .unwrap_or_else(|| theme.text_theme.body_medium.clone());
        let child = self
            .child
            .clone()
            .unwrap_or_else(|| SizedBox::shrink().into_widget());
        let contents = DefaultTextStyle::new(style, child).into_widget();
        if self.kind == MaterialType::Transparency {
            return contents;
        }
        let base = self.color.unwrap_or(match self.kind {
            MaterialType::Canvas => theme.canvas_color,
            MaterialType::Card => theme.color_scheme.surface,
            _ => Color::TRANSPARENT,
        });
        let color = apply_surface_tint(base, self.surface_tint_color, self.elevation);
        MaterialShapeBox {
            config: RenderMaterialShape {
                shape: self.effective_shape(),
                side: self.side,
                color,
                shadow_color: self.shadow_color.unwrap_or(theme.shadow_color),
                elevation: self.elevation,
                clip_behavior: self.clip_behavior,
            },
            child: Some(contents),
        }
        .into_widget()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tint_opacity_levels() {
        assert_eq!(surface_tint_opacity(0.0), 0.0);
        assert!((surface_tint_opacity(1.0) - 0.05).abs() < 1e-12);
        assert!((surface_tint_opacity(3.0) - 0.08).abs() < 1e-12);
        assert!((surface_tint_opacity(2.0) - 0.065).abs() < 1e-12);
        assert!((surface_tint_opacity(20.0) - 0.14).abs() < 1e-12);
    }

    #[test]
    fn alpha_blend_opaque() {
        let c = alpha_blend(Color::new(1.0, 0.0, 0.0, 0.5), Color::WHITE);
        assert!((c.r - 1.0).abs() < 1e-6 && (c.g - 0.5).abs() < 1e-6 && c.a == 1.0);
        assert_eq!(alpha_blend(Color::TRANSPARENT, Color::WHITE), Color::WHITE);
    }
}
