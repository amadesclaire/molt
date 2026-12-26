//! The recorded drawing commands.

use std::sync::Arc;

use molt_core::{Affine, Color, Offset, RRect, Rect};

use crate::{BlendMode, GlyphRun, Image, Paint, PaintStyle, Path, shadow_layers};

/// Half the side of [`DisplayList::UNBOUNDED`].
const UNBOUNDED_EXTENT: f64 = 1.0e9;

/// One recorded drawing command.
///
/// Coordinates are in the canvas's current local space: the composition of
/// every [`Transform`](Self::Transform) still in effect at that point.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawOp {
    /// Pushes the current transform and clip.
    Save,
    /// Pushes the current transform and clip and starts an offscreen layer.
    ///
    /// When the matching [`Restore`](Self::Restore) runs, the layer is
    /// composited back with `opacity` and `blend_mode`. `bounds` is an
    /// optional hint, in local coordinates, of the area the layer covers.
    SaveLayer {
        /// Area the layer covers, if known.
        bounds: Option<Rect>,
        /// Opacity the layer is composited with, `0.0..=1.0`.
        opacity: f32,
        /// How the layer is combined with what is below it.
        blend_mode: BlendMode,
    },
    /// Pops the state pushed by the matching [`Save`](Self::Save) or
    /// [`SaveLayer`](Self::SaveLayer), compositing the layer for the latter.
    Restore,
    /// Multiplies the current transform by this one: `current = current * t`,
    /// so `t` applies to later coordinates before the transforms already in
    /// effect, as in Flutter's `Canvas.transform`.
    Transform(Affine),
    /// Intersects the clip with a rectangle.
    ClipRect(Rect),
    /// Intersects the clip with a rounded rectangle.
    ClipRRect(RRect),
    /// Intersects the clip with a path, using the path's own fill type.
    ClipPath(Path),
    /// Draws a rectangle.
    DrawRect {
        /// The rectangle.
        rect: Rect,
        /// How to draw it.
        paint: Paint,
    },
    /// Draws a rounded rectangle.
    DrawRRect {
        /// The rounded rectangle.
        rrect: RRect,
        /// How to draw it.
        paint: Paint,
    },
    /// Draws the ellipse inscribed in a rectangle.
    DrawOval {
        /// The rectangle the ellipse fits in.
        rect: Rect,
        /// How to draw it.
        paint: Paint,
    },
    /// Draws a line segment. Lines are always stroked, whatever the paint style.
    DrawLine {
        /// Start point.
        p1: Offset,
        /// End point.
        p2: Offset,
        /// How to draw it.
        paint: Paint,
    },
    /// Draws a path, filled with the nonzero rule or stroked.
    DrawPath {
        /// The path.
        path: Path,
        /// How to draw it.
        paint: Paint,
    },
    /// Draws a run of positioned glyphs with a paint.
    ///
    /// The paint's color (with its alpha) or shader, blend mode and style
    /// apply: a stroke paint outlines the glyphs. A shader is in the
    /// canvas's local coordinates, not the run's. Mask blur does not apply
    /// to glyphs: backends draw them sharp.
    DrawGlyphRun {
        /// The glyphs.
        run: GlyphRun,
        /// Where the run origin sits in local coordinates.
        origin: Offset,
        /// How to draw it.
        paint: Paint,
    },
    /// Fills the whole current clip with a paint, Flutter's `drawPaint`.
    ///
    /// The paint's style is ignored. A shader keeps its local coordinates.
    DrawPaint {
        /// How to fill.
        paint: Paint,
    },
    /// Draws the area between two rounded rectangles, Flutter's `drawDRRect`.
    ///
    /// Nothing is drawn unless `inner` lies inside `outer`.
    DrawDRRect {
        /// The outer edge.
        outer: RRect,
        /// The inner edge.
        inner: RRect,
        /// How to draw it.
        paint: Paint,
    },
    /// Draws an arc of the ellipse inscribed in `rect`, Flutter's `drawArc`.
    ///
    /// Angles are radians, clockwise on screen from the positive x axis.
    /// With `use_center` the arc is closed through the center into a pie
    /// slice. Otherwise a fill closes it with a chord and a stroke leaves it
    /// open.
    DrawArc {
        /// The rectangle the ellipse fits in.
        rect: Rect,
        /// Where the arc starts.
        start_angle: f64,
        /// How far the arc runs. Values beyond a full turn draw the full
        /// ellipse.
        sweep_angle: f64,
        /// Whether the arc is closed through the center.
        use_center: bool,
        /// How to draw it.
        paint: Paint,
    },
    /// Draws the shadow of a shape lifted to `elevation`, Flutter's
    /// `drawShadow`. See [`shadow_layers`](crate::shadow_layers) for the
    /// model.
    DrawShadow {
        /// The outline of the shape casting the shadow.
        path: Path,
        /// The shadow color.
        color: Color,
        /// How high the shape floats, in logical pixels.
        elevation: f64,
        /// Whether the shape is see-through. Recorded for fidelity; the
        /// current model draws the same shadow either way.
        transparent_occluder: bool,
    },
    /// Draws an image at its natural size, its top-left corner at `offset`.
    ///
    /// The paint's color alpha scales the image, its blend mode and filter
    /// quality apply.
    DrawImage {
        /// The image.
        image: Image,
        /// Where its top-left corner goes.
        offset: Offset,
        /// How to draw it.
        paint: Paint,
    },
    /// Draws the `src` part of an image (in image pixels) scaled into `dst`.
    DrawImageRect {
        /// The image.
        image: Image,
        /// The part to draw, in image pixels.
        src: Rect,
        /// Where it goes, in local coordinates.
        dst: Rect,
        /// How to draw it.
        paint: Paint,
    },
    /// Plays back another display list under the current transform and clip.
    DrawDisplayList(Arc<DisplayList>),
}

/// An immutable list of drawing commands, recorded by a
/// [`Canvas`](crate::Canvas).
///
/// Plain data, so paint output can be compared in unit tests without a GPU.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplayList {
    ops: Vec<DrawOp>,
}

impl DisplayList {
    /// What [`bounds`](Self::bounds) reports for drawing that covers
    /// everything, such as [`DrawOp::DrawPaint`] with no clip: a square
    /// `2e9` logical pixels wide, centered on the origin.
    ///
    /// It is finite so that it can still be transformed, intersected and
    /// unioned like any other rectangle.
    pub const UNBOUNDED: Rect = Rect::from_ltrb(
        -UNBOUNDED_EXTENT,
        -UNBOUNDED_EXTENT,
        UNBOUNDED_EXTENT,
        UNBOUNDED_EXTENT,
    );

    /// An empty display list.
    pub const fn new() -> Self {
        Self { ops: Vec::new() }
    }

    /// Wraps a list of ops as they are, without balancing saves and restores.
    ///
    /// Prefer recording with a [`Canvas`](crate::Canvas), which keeps them
    /// balanced.
    pub fn from_ops(ops: Vec<DrawOp>) -> Self {
        Self { ops }
    }

    /// The recorded ops, in order.
    pub fn ops(&self) -> &[DrawOp] {
        &self.ops
    }

    /// Number of ops, counting saves, restores, transforms and clips.
    pub fn len(&self) -> usize {
        self.ops.len()
    }

    /// Whether there are no ops at all.
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// A conservative bounding box of everything the list draws, in the
    /// list's own coordinate space.
    ///
    /// Takes transforms and clips into account: each drawn shape is mapped
    /// through the current transform (rotations and skews give the bounding
    /// box of the mapped shape) and intersected with the bounds of the
    /// current clip. Strokes grow the shape by half the stroke width, and
    /// hairlines (stroke width zero) by half a unit after the transform.
    /// Clips with a rounded rectangle or a path use their bounding box.
    /// `SaveLayer` bounds are a hint and do not clip. Stroke joins and caps
    /// are not accounted for beyond half the stroke width, so very sharp
    /// mitered corners and square caps can poke out.
    ///
    /// A paint with a mask blur grows the shape by three sigmas, in local
    /// coordinates. A shadow covers the bounds of its
    /// [layers](crate::shadow_layers). [`DrawOp::DrawPaint`] covers the
    /// current clip, or [`UNBOUNDED`](Self::UNBOUNDED) when nothing clips
    /// it. Arcs count their whole ellipse.
    ///
    /// A list that draws nothing, or whose drawing is clipped away entirely,
    /// gives [`Rect::ZERO`].
    pub fn bounds(&self) -> Rect {
        self.drawn_bounds().unwrap_or(Rect::ZERO)
    }

    /// The bounds of what the list draws, or `None` when it draws nothing.
    fn drawn_bounds(&self) -> Option<Rect> {
        let mut state = BoundsState {
            transform: Affine::IDENTITY,
            clip: None,
        };
        let mut stack: Vec<BoundsState> = Vec::new();
        let mut acc: Option<Rect> = None;

        for op in &self.ops {
            match op {
                DrawOp::Save | DrawOp::SaveLayer { .. } => stack.push(state),
                DrawOp::Restore => {
                    if let Some(saved) = stack.pop() {
                        state = saved;
                    }
                }
                DrawOp::Transform(t) => state.transform *= *t,
                DrawOp::ClipRect(rect) => state.clip_to(*rect),
                DrawOp::ClipRRect(rrect) => state.clip_to(rrect.rect),
                DrawOp::ClipPath(path) => state.clip_to(path.bounds()),
                DrawOp::DrawRect { rect, paint } | DrawOp::DrawOval { rect, paint } => {
                    state.add(&mut acc, *rect, paint);
                }
                DrawOp::DrawRRect { rrect, paint } => state.add(&mut acc, rrect.rect, paint),
                DrawOp::DrawLine { p1, p2, paint } => {
                    // Lines are always stroked.
                    let stroked = paint.clone().with_style(PaintStyle::Stroke);
                    state.add(&mut acc, Rect::from_points(*p1, *p2), &stroked);
                }
                DrawOp::DrawPath { path, paint } => {
                    if !path.is_empty() {
                        state.add(&mut acc, path.bounds(), paint);
                    }
                }
                DrawOp::DrawGlyphRun { run, origin, paint } => {
                    if !run.glyphs.is_empty() {
                        // Stroked text grows like a stroked shape. Glyphs
                        // are never blurred (see `DrawOp::DrawGlyphRun`).
                        let mut sharp = paint.clone();
                        sharp.mask_blur_sigma = None;
                        state.add(&mut acc, run.bounds.shift(*origin), &sharp);
                    }
                }
                DrawOp::DrawPaint { .. } => state.add_mapped(&mut acc, Self::UNBOUNDED),
                DrawOp::DrawDRRect { outer, paint, .. } => state.add(&mut acc, outer.rect, paint),
                DrawOp::DrawArc { rect, paint, .. } => state.add(&mut acc, *rect, paint),
                DrawOp::DrawShadow {
                    path,
                    color,
                    elevation,
                    ..
                } => {
                    if !path.is_empty() {
                        for layer in shadow_layers(path.bounds(), *color, *elevation) {
                            state.add_mapped(&mut acc, state.transform.transform_rect_bbox(layer.bounds()));
                        }
                    }
                }
                DrawOp::DrawImage { image, offset, paint } => {
                    state.add(&mut acc, image.bounds().shift(*offset), &fill_only(paint));
                }
                DrawOp::DrawImageRect { dst, paint, .. } => state.add(&mut acc, *dst, &fill_only(paint)),
                DrawOp::DrawDisplayList(list) => {
                    if let Some(child) = list.drawn_bounds() {
                        state.add_mapped(&mut acc, state.transform.transform_rect_bbox(child));
                    }
                }
            }
        }
        acc
    }
}

/// Images are never stroked, whatever the paint style says.
fn fill_only(paint: &Paint) -> Paint {
    paint.clone().with_style(PaintStyle::Fill)
}

/// Transform and clip while walking a display list for [`DisplayList::bounds`].
#[derive(Clone, Copy)]
struct BoundsState {
    transform: Affine,
    /// Bounds of the clip in the list's coordinate space. `None` means unclipped.
    clip: Option<Rect>,
}

impl BoundsState {
    fn clip_to(&mut self, local: Rect) {
        let mapped = self.transform.transform_rect_bbox(local);
        self.clip = Some(self.clip.map_or(mapped, |c| c.intersect(mapped)));
    }

    /// Adds a shape with local bounds `local` drawn with `paint`.
    fn add(&self, acc: &mut Option<Rect>, local: Rect, paint: &Paint) {
        let mut local = if paint.is_stroke() && paint.stroke_width > 0.0 {
            local.inflate(paint.stroke_width / 2.0)
        } else {
            local
        };
        if let Some(sigma) = paint.effective_blur_sigma() {
            local = local.inflate(3.0 * sigma);
        }
        let mut mapped = self.transform.transform_rect_bbox(local);
        if paint.is_stroke() && paint.stroke_width <= 0.0 {
            mapped = mapped.inflate(0.5);
        }
        self.add_mapped(acc, mapped);
    }

    /// Adds bounds already in the list's coordinate space, after clipping.
    fn add_mapped(&self, acc: &mut Option<Rect>, mapped: Rect) {
        let clipped = match self.clip {
            Some(clip) => clip.intersect(mapped),
            None => mapped,
        };
        // Zero-area bounds (a horizontal line, say) still count. Only bounds
        // turned inside out by the clip are dropped, and so are NaNs.
        if clipped.left <= clipped.right && clipped.top <= clipped.bottom {
            *acc = Some(acc.map_or(clipped, |a| a.expand_to_include(clipped)));
        }
    }
}

#[cfg(test)]
mod tests {
    use molt_core::{Color, Radius};

    use super::*;

    fn fill() -> Paint {
        Paint::fill(Color::RED)
    }

    fn rect_op(rect: Rect) -> DrawOp {
        DrawOp::DrawRect { rect, paint: fill() }
    }

    fn list(ops: Vec<DrawOp>) -> DisplayList {
        DisplayList::from_ops(ops)
    }

    #[test]
    fn glyph_run_bounds_follow_the_stroke_but_not_blur() {
        let run = GlyphRun {
            font: crate::FontBlob::new(vec![0_u8; 4], 0),
            font_size: 10.0,
            glyphs: vec![crate::Glyph {
                id: 1,
                x: 0.0,
                y: 0.0,
            }]
            .into(),
            normalized_coords: Vec::new().into(),
            synthetic_skew: None,
            hint: false,
            bounds: Rect::from_ltrb(0.0, -8.0, 20.0, 2.0),
        };
        let op = |paint: Paint| DrawOp::DrawGlyphRun {
            run: run.clone(),
            origin: Offset::new(10.0, 20.0),
            paint,
        };
        assert_eq!(
            list(vec![op(fill())]).bounds(),
            Rect::from_ltrb(10.0, 12.0, 30.0, 22.0)
        );
        assert_eq!(
            list(vec![op(Paint::stroke(Color::RED, 4.0))]).bounds(),
            Rect::from_ltrb(8.0, 10.0, 32.0, 24.0)
        );
        assert_eq!(
            list(vec![op(fill().with_mask_blur(5.0))]).bounds(),
            Rect::from_ltrb(10.0, 12.0, 30.0, 22.0)
        );
    }

    #[test]
    fn empty_list() {
        let l = DisplayList::new();
        assert!(l.is_empty());
        assert_eq!(l.len(), 0);
        assert_eq!(l.bounds(), Rect::ZERO);
        assert_eq!(l, DisplayList::default());
    }

    #[test]
    fn list_with_only_state_ops_has_zero_bounds() {
        let l = list(vec![
            DrawOp::Save,
            DrawOp::Transform(Affine::translate(Offset::new(5.0, 5.0))),
            DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)),
            DrawOp::Restore,
        ]);
        assert_eq!(l.len(), 4);
        assert!(!l.is_empty());
        assert_eq!(l.bounds(), Rect::ZERO);
    }

    #[test]
    fn bounds_union_of_shapes() {
        let l = list(vec![
            rect_op(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)),
            DrawOp::DrawOval {
                rect: Rect::from_ltwh(20.0, 5.0, 10.0, 30.0),
                paint: fill(),
            },
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(0.0, 0.0, 30.0, 35.0));
    }

    #[test]
    fn bounds_under_translate_and_scale() {
        let l = list(vec![
            DrawOp::Transform(Affine::translate(Offset::new(100.0, 50.0))),
            DrawOp::Transform(Affine::scale(2.0, 3.0)),
            rect_op(Rect::from_ltwh(1.0, 1.0, 10.0, 10.0)),
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(102.0, 53.0, 122.0, 83.0));
    }

    #[test]
    fn bounds_under_rotation_are_conservative() {
        let l = list(vec![
            DrawOp::Transform(Affine::rotate(std::f64::consts::FRAC_PI_4)),
            rect_op(Rect::from_ltrb(-1.0, -1.0, 1.0, 1.0)),
        ]);
        let b = l.bounds();
        let half_diag = 2.0_f64.sqrt();
        assert!((b.right - half_diag).abs() < 1e-9);
        assert!((b.top + half_diag).abs() < 1e-9);
    }

    #[test]
    fn save_restore_scopes_transform() {
        let l = list(vec![
            DrawOp::Save,
            DrawOp::Transform(Affine::translate(Offset::new(100.0, 0.0))),
            rect_op(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)),
            DrawOp::Restore,
            rect_op(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)),
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(0.0, 0.0, 110.0, 10.0));
    }

    #[test]
    fn save_layer_scopes_like_save_and_does_not_clip() {
        let l = list(vec![
            DrawOp::SaveLayer {
                bounds: Some(Rect::from_ltwh(0.0, 0.0, 5.0, 5.0)),
                opacity: 0.5,
                blend_mode: BlendMode::SrcOver,
            },
            DrawOp::Transform(Affine::translate(Offset::new(10.0, 10.0))),
            rect_op(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)),
            DrawOp::Restore,
            rect_op(Rect::from_ltwh(0.0, 0.0, 1.0, 1.0)),
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(0.0, 0.0, 20.0, 20.0));
    }

    #[test]
    fn restore_underflow_is_ignored() {
        let l = list(vec![
            DrawOp::Restore,
            DrawOp::Transform(Affine::translate(Offset::new(5.0, 0.0))),
            DrawOp::Restore,
            rect_op(Rect::from_ltwh(0.0, 0.0, 1.0, 1.0)),
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(5.0, 0.0, 6.0, 1.0));
    }

    #[test]
    fn clip_intersects_later_drawing() {
        let l = list(vec![
            DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 50.0, 50.0)),
            rect_op(Rect::from_ltwh(25.0, 25.0, 100.0, 100.0)),
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(25.0, 25.0, 50.0, 50.0));
    }

    #[test]
    fn clip_is_mapped_by_transform_at_clip_time() {
        let l = list(vec![
            DrawOp::Transform(Affine::translate(Offset::new(10.0, 10.0))),
            DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)),
            DrawOp::Transform(Affine::scale(10.0, 10.0)),
            rect_op(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)),
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(10.0, 10.0, 20.0, 20.0));
    }

    #[test]
    fn nested_clips_intersect_and_restore_drops_them() {
        let l = list(vec![
            DrawOp::Save,
            DrawOp::ClipRect(Rect::from_ltrb(0.0, 0.0, 30.0, 30.0)),
            DrawOp::ClipRRect(RRect::from_rect_and_radius(
                Rect::from_ltrb(10.0, 10.0, 40.0, 40.0),
                Radius::circular(4.0),
            )),
            rect_op(Rect::from_ltrb(0.0, 0.0, 100.0, 100.0)),
            DrawOp::Restore,
            rect_op(Rect::from_ltrb(90.0, 90.0, 95.0, 95.0)),
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(10.0, 10.0, 95.0, 95.0));
    }

    #[test]
    fn clip_path_uses_path_bounds() {
        let mut path = Path::new();
        path.add_oval(Rect::from_ltrb(0.0, 0.0, 10.0, 10.0));
        let l = list(vec![
            DrawOp::ClipPath(path),
            rect_op(Rect::from_ltrb(-5.0, -5.0, 5.0, 5.0)),
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(0.0, 0.0, 5.0, 5.0));
    }

    #[test]
    fn fully_clipped_drawing_counts_for_nothing() {
        let l = list(vec![
            DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)),
            rect_op(Rect::from_ltwh(50.0, 50.0, 10.0, 10.0)),
        ]);
        assert_eq!(l.bounds(), Rect::ZERO);
    }

    #[test]
    fn stroke_inflates_by_half_width() {
        let l = list(vec![DrawOp::DrawRect {
            rect: Rect::from_ltwh(10.0, 10.0, 10.0, 10.0),
            paint: Paint::stroke(Color::BLACK, 4.0),
        }]);
        assert_eq!(l.bounds(), Rect::from_ltrb(8.0, 8.0, 22.0, 22.0));

        // The stroke scales with the transform.
        let scaled = list(vec![
            DrawOp::Transform(Affine::scale(2.0, 2.0)),
            DrawOp::DrawRect {
                rect: Rect::from_ltwh(10.0, 10.0, 10.0, 10.0),
                paint: Paint::stroke(Color::BLACK, 4.0),
            },
        ]);
        assert_eq!(scaled.bounds(), Rect::from_ltrb(16.0, 16.0, 44.0, 44.0));
    }

    #[test]
    fn lines_are_stroked_even_with_fill_paint() {
        let l = list(vec![DrawOp::DrawLine {
            p1: Offset::new(0.0, 10.0),
            p2: Offset::new(20.0, 10.0),
            paint: Paint::fill(Color::BLACK).with_stroke_width(2.0),
        }]);
        assert_eq!(l.bounds(), Rect::from_ltrb(-1.0, 9.0, 21.0, 11.0));
    }

    #[test]
    fn hairline_grows_by_half_a_unit() {
        let l = list(vec![DrawOp::DrawLine {
            p1: Offset::new(0.0, 10.0),
            p2: Offset::new(20.0, 10.0),
            paint: Paint::stroke(Color::BLACK, 0.0),
        }]);
        assert_eq!(l.bounds(), Rect::from_ltrb(-0.5, 9.5, 20.5, 10.5));
    }

    #[test]
    fn rrect_and_path_bounds() {
        let mut path = Path::new();
        path.move_to(Offset::new(5.0, 5.0))
            .line_to(Offset::new(15.0, 25.0));
        let l = list(vec![
            DrawOp::DrawRRect {
                rrect: RRect::from_rect_and_radius(
                    Rect::from_ltwh(0.0, 0.0, 4.0, 4.0),
                    Radius::circular(1.0),
                ),
                paint: fill(),
            },
            DrawOp::DrawPath { path, paint: fill() },
            DrawOp::DrawPath {
                path: Path::new(),
                paint: fill(),
            },
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(0.0, 0.0, 15.0, 25.0));
    }

    #[test]
    fn nested_display_list_bounds() {
        let child = Arc::new(list(vec![rect_op(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0))]));
        let parent = list(vec![
            DrawOp::Transform(Affine::translate(Offset::new(5.0, 5.0))),
            DrawOp::DrawDisplayList(Arc::clone(&child)),
            DrawOp::Transform(Affine::scale(2.0, 2.0)),
            DrawOp::DrawDisplayList(child),
        ]);
        assert_eq!(parent.bounds(), Rect::from_ltrb(5.0, 5.0, 25.0, 25.0));

        let empty_child = list(vec![DrawOp::DrawDisplayList(Arc::new(DisplayList::new()))]);
        assert_eq!(empty_child.bounds(), Rect::ZERO);
    }

    #[test]
    fn nested_display_list_is_clipped() {
        let child = Arc::new(list(vec![rect_op(Rect::from_ltwh(0.0, 0.0, 100.0, 100.0))]));
        let parent = list(vec![
            DrawOp::ClipRect(Rect::from_ltwh(10.0, 10.0, 5.0, 5.0)),
            DrawOp::DrawDisplayList(child),
        ]);
        assert_eq!(parent.bounds(), Rect::from_ltrb(10.0, 10.0, 15.0, 15.0));
    }

    #[test]
    fn blur_inflates_by_three_sigma_in_local_space() {
        let l = list(vec![
            DrawOp::Transform(Affine::scale(2.0, 2.0)),
            DrawOp::DrawRect {
                rect: Rect::from_ltwh(10.0, 10.0, 10.0, 10.0),
                paint: fill().with_mask_blur(2.0),
            },
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(8.0, 8.0, 52.0, 52.0));
        // Degenerate sigmas do not inflate.
        let l = list(vec![DrawOp::DrawRect {
            rect: Rect::from_ltwh(0.0, 0.0, 1.0, 1.0),
            paint: fill().with_mask_blur(-1.0),
        }]);
        assert_eq!(l.bounds(), Rect::from_ltwh(0.0, 0.0, 1.0, 1.0));
    }

    #[test]
    fn draw_paint_covers_the_clip_or_everything() {
        let paint_op = DrawOp::DrawPaint { paint: fill() };
        assert_eq!(list(vec![paint_op.clone()]).bounds(), DisplayList::UNBOUNDED);
        // Under a transform it still covers everything: it is in device space.
        let l = list(vec![DrawOp::Transform(Affine::scale(0.5, 0.5)), paint_op.clone()]);
        assert_eq!(l.bounds(), DisplayList::UNBOUNDED);
        let l = list(vec![
            DrawOp::Save,
            DrawOp::Transform(Affine::translate(Offset::new(5.0, 5.0))),
            DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 20.0, 10.0)),
            paint_op.clone(),
            DrawOp::Restore,
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(5.0, 5.0, 25.0, 15.0));
        // A clipped nested list keeps an unbounded paint inside the clip.
        let parent = list(vec![
            DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 3.0, 4.0)),
            DrawOp::DrawDisplayList(Arc::new(list(vec![paint_op]))),
        ]);
        assert_eq!(parent.bounds(), Rect::from_ltwh(0.0, 0.0, 3.0, 4.0));
    }

    #[test]
    fn drrect_arc_and_image_bounds() {
        let outer = RRect::from_rect_and_radius(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0), Radius::circular(2.0));
        let inner = RRect::from_rect_and_radius(Rect::from_ltwh(2.0, 2.0, 6.0, 6.0), Radius::circular(1.0));
        let l = list(vec![DrawOp::DrawDRRect {
            outer,
            inner,
            paint: Paint::stroke(Color::BLACK, 2.0),
        }]);
        assert_eq!(l.bounds(), Rect::from_ltrb(-1.0, -1.0, 11.0, 11.0));

        let l = list(vec![DrawOp::DrawArc {
            rect: Rect::from_ltwh(20.0, 20.0, 10.0, 6.0),
            start_angle: 0.0,
            sweep_angle: 0.1,
            use_center: false,
            paint: fill(),
        }]);
        assert_eq!(l.bounds(), Rect::from_ltwh(20.0, 20.0, 10.0, 6.0));

        let image = Image::new(4, 3, vec![0u8; 48]).unwrap();
        let l = list(vec![
            DrawOp::DrawImage {
                image: image.clone(),
                offset: Offset::new(10.0, 20.0),
                // Images are never stroked.
                paint: Paint::stroke(Color::BLACK, 10.0),
            },
            DrawOp::DrawImageRect {
                image,
                src: Rect::from_ltwh(0.0, 0.0, 2.0, 2.0),
                dst: Rect::from_ltwh(50.0, 50.0, 8.0, 8.0),
                paint: fill(),
            },
        ]);
        assert_eq!(l.bounds(), Rect::from_ltrb(10.0, 20.0, 58.0, 58.0));
    }

    #[test]
    fn shadow_bounds_cover_both_layers() {
        let mut path = Path::new();
        path.add_rect(Rect::from_ltwh(10.0, 10.0, 20.0, 20.0));
        let l = list(vec![DrawOp::DrawShadow {
            path: path.clone(),
            color: Color::BLACK,
            elevation: 4.0,
            transparent_occluder: true,
        }]);
        // Ambient: sigma 1, grown by 3. Spot: down 2, sigma 2, grown by 6.
        assert_eq!(l.bounds(), Rect::from_ltrb(4.0, 6.0, 36.0, 38.0));
        let flat = list(vec![DrawOp::DrawShadow {
            path,
            color: Color::BLACK,
            elevation: 0.0,
            transparent_occluder: false,
        }]);
        assert_eq!(flat.bounds(), Rect::ZERO);
        let empty = list(vec![DrawOp::DrawShadow {
            path: Path::new(),
            color: Color::BLACK,
            elevation: 4.0,
            transparent_occluder: false,
        }]);
        assert_eq!(empty.bounds(), Rect::ZERO);
    }

    #[test]
    fn nested_list_clipped_away_adds_nothing() {
        let child = Arc::new(list(vec![
            DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 1.0, 1.0)),
            rect_op(Rect::from_ltwh(50.0, 50.0, 1.0, 1.0)),
        ]));
        let parent = list(vec![
            rect_op(Rect::from_ltwh(10.0, 10.0, 1.0, 1.0)),
            DrawOp::Transform(Affine::translate(Offset::new(100.0, 100.0))),
            DrawOp::DrawDisplayList(child),
        ]);
        assert_eq!(parent.bounds(), Rect::from_ltrb(10.0, 10.0, 11.0, 11.0));
    }
}
