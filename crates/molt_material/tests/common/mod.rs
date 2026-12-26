//! Helpers shared by the widget tests: flattening display lists into ops
//! in root coordinates, and small finders.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, reason = "test helpers")]

use molt_core::{Affine, Color, Offset, RRect, Rect, Size};
use molt_material::{MaterialApp, ThemeData};
use molt_paint::{DisplayList, DrawOp, Paint, PaintStyle, Path};
use molt_widgets::testing::WidgetTester;
use molt_widgets::{Align, IntoWidget, Widget};

/// A draw op with its geometry mapped to root coordinates (translation and
/// scale only).
#[derive(Clone, Debug, PartialEq)]
pub enum Drawn {
    /// A rectangle.
    Rect(Rect, Paint),
    /// A rounded rectangle.
    RRect(RRect, Paint),
    /// An oval (circles too) by its bounds.
    Oval(Rect, Paint),
    /// A path by its bounds, with the path itself.
    Path(Rect, Path, Paint),
    /// A line.
    Line(Offset, Offset, Paint),
    /// An arc.
    Arc {
        /// Bounds of the ellipse.
        rect: Rect,
        /// Start angle.
        start: f64,
        /// Sweep angle.
        sweep: f64,
        /// Paint.
        paint: Paint,
    },
    /// A shadow by its path bounds.
    Shadow(Rect, Color, f64),
    /// A glyph run by origin.
    Glyphs(Offset, Color),
}

impl Drawn {
    /// The paint, if the op has one.
    pub fn paint(&self) -> Option<&Paint> {
        match self {
            Self::Rect(_, p)
            | Self::RRect(_, p)
            | Self::Oval(_, p)
            | Self::Path(_, _, p)
            | Self::Line(_, _, p)
            | Self::Arc { paint: p, .. } => Some(p),
            Self::Shadow(..) | Self::Glyphs(..) => None,
        }
    }

    /// The color of the paint or shadow or glyphs.
    pub fn color(&self) -> Color {
        match self {
            Self::Shadow(_, c, _) | Self::Glyphs(_, c) => *c,
            other => other.paint().map_or(Color::TRANSPARENT, |p| p.color),
        }
    }

    /// Whether this is a filled shape.
    pub fn is_fill(&self) -> bool {
        self.paint().is_some_and(|p| p.style == PaintStyle::Fill)
    }

    /// The bounds of the geometry.
    pub fn bounds(&self) -> Rect {
        match self {
            Self::Rect(r, _) | Self::Oval(r, _) | Self::Path(r, _, _) | Self::Shadow(r, _, _) => *r,
            Self::RRect(r, _) => r.rect,
            Self::Arc { rect, .. } => *rect,
            Self::Line(a, b, _) => Rect::from_points(*a, *b),
            Self::Glyphs(o, _) => Rect::from_origin_size(*o, Size::ZERO),
        }
    }
}

fn map_rect(t: Affine, r: Rect) -> Rect {
    t.transform_rect_bbox(r)
}

fn map_rrect(t: Affine, r: RRect) -> RRect {
    let [a, _, _, d, _, _] = t.coeffs();
    let scale =
        |radius: molt_core::Radius| molt_core::Radius::elliptical(radius.x * a.abs(), radius.y * d.abs());
    RRect {
        rect: map_rect(t, r.rect),
        top_left: scale(r.top_left),
        top_right: scale(r.top_right),
        bottom_right: scale(r.bottom_right),
        bottom_left: scale(r.bottom_left),
    }
}

/// Every draw op of `list`, nested lists expanded, in paint order, mapped
/// to root coordinates.
pub fn flatten(list: &DisplayList) -> Vec<Drawn> {
    let mut out = Vec::new();
    walk(list, Affine::IDENTITY, &mut out);
    out
}

fn walk(list: &DisplayList, base: Affine, out: &mut Vec<Drawn>) {
    let mut stack = vec![base];
    let mut t = base;
    for op in list.ops() {
        match op {
            DrawOp::Save | DrawOp::SaveLayer { .. } => stack.push(t),
            DrawOp::Restore => {
                t = stack.pop().unwrap_or(base);
                if stack.is_empty() {
                    stack.push(base);
                }
            }
            DrawOp::Transform(m) => t *= *m,
            DrawOp::DrawRect { rect, paint } => out.push(Drawn::Rect(map_rect(t, *rect), paint.clone())),
            // A blurred fill is a layer of a shape shadow (see
            // `molt_material::paint_shape_shadow`): reported as a shadow
            // whose elevation is four times the blur sigma, so the ambient
            // layer reads as the elevation itself.
            DrawOp::DrawRRect { rrect, paint } if paint.mask_blur_sigma.is_some() => {
                out.push(Drawn::Shadow(
                    map_rect(t, rrect.rect),
                    paint.color,
                    4.0 * paint.mask_blur_sigma.unwrap_or(0.0),
                ));
            }
            DrawOp::DrawOval { rect, paint } if paint.mask_blur_sigma.is_some() => {
                out.push(Drawn::Shadow(
                    map_rect(t, *rect),
                    paint.color,
                    4.0 * paint.mask_blur_sigma.unwrap_or(0.0),
                ));
            }
            DrawOp::DrawRRect { rrect, paint } => out.push(Drawn::RRect(map_rrect(t, *rrect), paint.clone())),
            DrawOp::DrawOval { rect, paint } => out.push(Drawn::Oval(map_rect(t, *rect), paint.clone())),
            DrawOp::DrawPath { path, paint } => {
                let p = path.transform(&t);
                out.push(Drawn::Path(p.bounds(), p, paint.clone()));
            }
            DrawOp::DrawLine { p1, p2, paint } => {
                out.push(Drawn::Line(
                    t.transform_point(*p1),
                    t.transform_point(*p2),
                    paint.clone(),
                ));
            }
            DrawOp::DrawArc {
                rect,
                start_angle,
                sweep_angle,
                paint,
                ..
            } => out.push(Drawn::Arc {
                rect: map_rect(t, *rect),
                start: *start_angle,
                sweep: *sweep_angle,
                paint: paint.clone(),
            }),
            DrawOp::DrawShadow {
                path,
                color,
                elevation,
                ..
            } => {
                // Expanded into its ambient and spot layers, reported like
                // the blurred fills above (elevation four times the sigma).
                let bounds = path.transform(&t).bounds();
                for layer in molt_paint::shadow_layers(bounds, *color, *elevation) {
                    out.push(Drawn::Shadow(layer.rect, layer.color, 4.0 * layer.sigma));
                }
            }
            DrawOp::DrawGlyphRun { origin, paint, .. } => {
                out.push(Drawn::Glyphs(t.transform_point(*origin), paint.color));
            }
            DrawOp::DrawDisplayList(inner) => walk(inner, t, out),
            _ => {}
        }
    }
}

/// The flattened ops of the tester's last frame.
pub fn drawn(tester: &WidgetTester) -> Vec<Drawn> {
    flatten(&tester.display_list().expect("a frame was pumped"))
}

/// Wraps `child` in a `MaterialApp` with `theme`, aligned top left so it
/// takes its own size.
pub fn app_with<M>(theme: ThemeData, child: impl IntoWidget<M>) -> Widget {
    MaterialApp::new(Align::new(molt_core::Alignment::TOP_LEFT).child(child))
        .theme(theme)
        .into_widget()
}

/// [`app_with`] the baseline light theme.
pub fn app<M>(child: impl IntoWidget<M>) -> Widget {
    app_with(ThemeData::light(), child)
}

/// Whether two colors match to 8 bits.
pub fn same_color(a: Color, b: Color) -> bool {
    a.to_rgba8() == b.to_rgba8()
}

/// Ops whose color matches `color` to 8 bits.
pub fn with_color(ops: &[Drawn], color: Color) -> Vec<Drawn> {
    ops.iter()
        .filter(|d| same_color(d.color(), color))
        .cloned()
        .collect()
}

/// The width of `text` laid out in `style` by the bundled fonts, found by
/// pumping a bare `Text`.
pub fn text_width(style: molt_text::TextStyle, text: &str) -> f64 {
    let mut t = WidgetTester::new();
    t.pump_widget(molt_widgets::Directionality::new(
        molt_core::TextDirection::Ltr,
        Align::new(molt_core::Alignment::TOP_LEFT).child(molt_widgets::Text::new(text).style(style)),
    ))
    .unwrap();
    let e = t.find_by_type::<molt_widgets::RichText>()[0];
    t.size(e).unwrap().width
}
