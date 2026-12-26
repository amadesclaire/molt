//! The recorder that builds display lists.

use std::sync::Arc;

use molt_core::{Affine, Color, Offset, RRect, Rect};

use crate::{BlendMode, DisplayList, DrawOp, GlyphRun, Image, Paint, Path};

/// Records drawing commands into a [`DisplayList`].
///
/// Mirrors Flutter's `Canvas`. Every call appends one [`DrawOp`] and nothing
/// is drawn until a backend plays the list back. Coordinates are in the
/// current local space, set up by [`translate`](Self::translate),
/// [`scale`](Self::scale), [`rotate`](Self::rotate) and
/// [`transform`](Self::transform).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Canvas {
    ops: Vec<DrawOp>,
    /// Number of `Save` and `SaveLayer` ops not yet closed by a `Restore`.
    open_saves: usize,
}

impl Canvas {
    /// A canvas with nothing recorded.
    pub const fn new() -> Self {
        Self {
            ops: Vec::new(),
            open_saves: 0,
        }
    }

    /// The ops recorded so far.
    pub fn ops(&self) -> &[DrawOp] {
        &self.ops
    }

    /// Saves the current transform and clip until the matching
    /// [`restore`](Self::restore).
    pub fn save(&mut self) {
        self.ops.push(DrawOp::Save);
        self.open_saves += 1;
    }

    /// Like [`save`](Self::save), but also redirects drawing into an
    /// offscreen layer that is composited back with `opacity` on the
    /// matching [`restore`](Self::restore).
    ///
    /// `bounds` optionally tells the backend how large the layer needs to be,
    /// in local coordinates.
    pub fn save_layer(&mut self, bounds: Option<Rect>, opacity: f32) {
        self.save_layer_with_blend(bounds, opacity, BlendMode::SrcOver);
    }

    /// Like [`save_layer`](Self::save_layer), but the layer is combined
    /// with what is below it using `blend_mode`.
    pub fn save_layer_with_blend(&mut self, bounds: Option<Rect>, opacity: f32, blend_mode: BlendMode) {
        self.ops.push(DrawOp::SaveLayer {
            bounds,
            opacity,
            blend_mode,
        });
        self.open_saves += 1;
    }

    /// Flutter's `saveLayer(bounds, paint)`: the layer is composited with
    /// the paint's color alpha as opacity and the paint's blend mode. The
    /// rest of the paint is ignored.
    pub fn save_layer_with_paint(&mut self, bounds: Option<Rect>, paint: &Paint) {
        self.save_layer_with_blend(bounds, paint.color.a, paint.blend_mode);
    }

    /// Restores the state saved by the most recent unmatched
    /// [`save`](Self::save) or [`save_layer`](Self::save_layer).
    ///
    /// Ignored when nothing is saved, as in Flutter.
    pub fn restore(&mut self) {
        if self.open_saves > 0 {
            self.ops.push(DrawOp::Restore);
            self.open_saves -= 1;
        }
    }

    /// The number of saved states, plus one for the initial state.
    ///
    /// Starts at 1, as Flutter's `getSaveCount` does.
    pub fn save_count(&self) -> usize {
        self.open_saves + 1
    }

    /// Restores until [`save_count`](Self::save_count) equals `count`.
    ///
    /// Counts below 1 are treated as 1. Does nothing when the save count is
    /// already at or below `count`.
    pub fn restore_to_count(&mut self, count: usize) {
        let target = count.max(1);
        while self.save_count() > target {
            self.restore();
        }
    }

    /// Moves the origin by `dx`, `dy` in the current local space.
    pub fn translate(&mut self, dx: f64, dy: f64) {
        self.transform(Affine::translate(Offset::new(dx, dy)));
    }

    /// Scales the current local space by `sx` horizontally and `sy`
    /// vertically.
    pub fn scale(&mut self, sx: f64, sy: f64) {
        self.transform(Affine::scale(sx, sy));
    }

    /// Rotates the current local space by `radians`, clockwise on screen.
    pub fn rotate(&mut self, radians: f64) {
        self.transform(Affine::rotate(radians));
    }

    /// Multiplies the current transform by `transform`, so it applies to
    /// later coordinates before the transforms already in effect.
    pub fn transform(&mut self, transform: Affine) {
        self.ops.push(DrawOp::Transform(transform));
    }

    /// Intersects the clip with `rect`.
    pub fn clip_rect(&mut self, rect: Rect) {
        self.ops.push(DrawOp::ClipRect(rect));
    }

    /// Intersects the clip with `rrect`.
    pub fn clip_rrect(&mut self, rrect: RRect) {
        self.ops.push(DrawOp::ClipRRect(rrect));
    }

    /// Intersects the clip with `path`.
    pub fn clip_path(&mut self, path: &Path) {
        self.ops.push(DrawOp::ClipPath(path.clone()));
    }

    /// Draws `rect`.
    pub fn draw_rect(&mut self, rect: Rect, paint: &Paint) {
        self.ops.push(DrawOp::DrawRect {
            rect,
            paint: paint.clone(),
        });
    }

    /// Draws `rrect`.
    pub fn draw_rrect(&mut self, rrect: RRect, paint: &Paint) {
        self.ops.push(DrawOp::DrawRRect {
            rrect,
            paint: paint.clone(),
        });
    }

    /// Draws the ellipse inscribed in `rect`.
    pub fn draw_oval(&mut self, rect: Rect, paint: &Paint) {
        self.ops.push(DrawOp::DrawOval {
            rect,
            paint: paint.clone(),
        });
    }

    /// Draws a circle. Recorded as a [`DrawOp::DrawOval`] of its bounding square.
    pub fn draw_circle(&mut self, center: Offset, radius: f64, paint: &Paint) {
        self.draw_oval(Rect::from_center(center, radius * 2.0, radius * 2.0), paint);
    }

    /// Draws a line from `p1` to `p2`. Lines are always stroked.
    pub fn draw_line(&mut self, p1: Offset, p2: Offset, paint: &Paint) {
        self.ops.push(DrawOp::DrawLine {
            p1,
            p2,
            paint: paint.clone(),
        });
    }

    /// Draws `path`.
    pub fn draw_path(&mut self, path: &Path, paint: &Paint) {
        self.ops.push(DrawOp::DrawPath {
            path: path.clone(),
            paint: paint.clone(),
        });
    }

    /// Draws a glyph run with its origin at `origin`.
    pub fn draw_glyph_run(&mut self, run: &GlyphRun, origin: Offset, paint: &Paint) {
        self.ops.push(DrawOp::DrawGlyphRun {
            run: run.clone(),
            origin,
            paint: paint.clone(),
        });
    }

    /// Fills the whole current clip with `paint`, Flutter's `drawPaint`.
    pub fn draw_paint(&mut self, paint: &Paint) {
        self.ops.push(DrawOp::DrawPaint { paint: paint.clone() });
    }

    /// Fills the whole current clip with `color` combined by `blend_mode`,
    /// Flutter's `drawColor`. Recorded as a [`DrawOp::DrawPaint`].
    pub fn draw_color(&mut self, color: Color, blend_mode: BlendMode) {
        self.ops.push(DrawOp::DrawPaint {
            paint: Paint::fill(color).with_blend_mode(blend_mode),
        });
    }

    /// Draws the area between `outer` and `inner`, Flutter's `drawDRRect`.
    pub fn draw_drrect(&mut self, outer: RRect, inner: RRect, paint: &Paint) {
        self.ops.push(DrawOp::DrawDRRect {
            outer,
            inner,
            paint: paint.clone(),
        });
    }

    /// Draws an arc of the ellipse inscribed in `rect`, Flutter's `drawArc`.
    /// See [`DrawOp::DrawArc`].
    pub fn draw_arc(
        &mut self,
        rect: Rect,
        start_angle: f64,
        sweep_angle: f64,
        use_center: bool,
        paint: &Paint,
    ) {
        self.ops.push(DrawOp::DrawArc {
            rect,
            start_angle,
            sweep_angle,
            use_center,
            paint: paint.clone(),
        });
    }

    /// Draws the shadow of `path` lifted to `elevation`, Flutter's
    /// `drawShadow`. See [`shadow_layers`](crate::shadow_layers) for the
    /// model.
    pub fn draw_shadow(&mut self, path: &Path, color: Color, elevation: f64, transparent_occluder: bool) {
        self.ops.push(DrawOp::DrawShadow {
            path: path.clone(),
            color,
            elevation,
            transparent_occluder,
        });
    }

    /// Draws `image` at its natural size with its top-left corner at
    /// `offset`.
    pub fn draw_image(&mut self, image: &Image, offset: Offset, paint: &Paint) {
        self.ops.push(DrawOp::DrawImage {
            image: image.clone(),
            offset,
            paint: paint.clone(),
        });
    }

    /// Draws the `src` part of `image`, in image pixels, scaled into `dst`.
    pub fn draw_image_rect(&mut self, image: &Image, src: Rect, dst: Rect, paint: &Paint) {
        self.ops.push(DrawOp::DrawImageRect {
            image: image.clone(),
            src,
            dst,
            paint: paint.clone(),
        });
    }

    /// Plays back `list` under the current transform and clip.
    ///
    /// Takes a [`DisplayList`] or an `Arc<DisplayList>`. Passing an `Arc`
    /// shares the list without copying it.
    pub fn draw_display_list(&mut self, list: impl Into<Arc<DisplayList>>) {
        self.ops.push(DrawOp::DrawDisplayList(list.into()));
    }

    /// Closes any open saves and returns the recorded list.
    pub fn finish(mut self) -> DisplayList {
        self.restore_to_count(1);
        DisplayList::from_ops(self.ops)
    }
}

#[cfg(test)]
mod tests {
    use molt_core::{Color, Radius};

    use super::*;

    fn red() -> Paint {
        Paint::fill(Color::RED)
    }

    #[test]
    fn records_typical_usage() {
        let mut c = Canvas::new();
        c.save();
        c.translate(10.0, 20.0);
        c.clip_rect(Rect::from_ltwh(0.0, 0.0, 100.0, 50.0));
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 100.0, 50.0), &red());
        c.restore();
        c.draw_line(
            Offset::ZERO,
            Offset::new(5.0, 5.0),
            &Paint::stroke(Color::BLACK, 1.0),
        );
        let list = c.finish();
        assert_eq!(
            list.ops(),
            &[
                DrawOp::Save,
                DrawOp::Transform(Affine::translate(Offset::new(10.0, 20.0))),
                DrawOp::ClipRect(Rect::from_ltwh(0.0, 0.0, 100.0, 50.0)),
                DrawOp::DrawRect {
                    rect: Rect::from_ltwh(0.0, 0.0, 100.0, 50.0),
                    paint: red(),
                },
                DrawOp::Restore,
                DrawOp::DrawLine {
                    p1: Offset::ZERO,
                    p2: Offset::new(5.0, 5.0),
                    paint: Paint::stroke(Color::BLACK, 1.0),
                },
            ]
        );
    }

    #[test]
    fn transforms_record_as_affines() {
        let mut c = Canvas::new();
        c.scale(2.0, 3.0);
        c.rotate(0.5);
        c.transform(Affine::new([1.0, 0.0, 0.5, 1.0, 0.0, 0.0]));
        assert_eq!(
            c.finish().ops(),
            &[
                DrawOp::Transform(Affine::scale(2.0, 3.0)),
                DrawOp::Transform(Affine::rotate(0.5)),
                DrawOp::Transform(Affine::new([1.0, 0.0, 0.5, 1.0, 0.0, 0.0])),
            ]
        );
    }

    #[test]
    fn shapes_and_clips() {
        let rr = RRect::from_rect_and_radius(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0), Radius::circular(2.0));
        let mut path = Path::new();
        path.move_to(Offset::ZERO).line_to(Offset::new(1.0, 1.0));
        let mut c = Canvas::new();
        c.clip_rrect(rr);
        c.clip_path(&path);
        c.draw_rrect(rr, &red());
        c.draw_oval(Rect::from_ltwh(0.0, 0.0, 4.0, 2.0), &red());
        c.draw_path(&path, &red());
        assert_eq!(c.ops().len(), 5);
        let list = c.finish();
        assert_eq!(
            list.ops(),
            &[
                DrawOp::ClipRRect(rr),
                DrawOp::ClipPath(path.clone()),
                DrawOp::DrawRRect {
                    rrect: rr,
                    paint: red()
                },
                DrawOp::DrawOval {
                    rect: Rect::from_ltwh(0.0, 0.0, 4.0, 2.0),
                    paint: red(),
                },
                DrawOp::DrawPath { path, paint: red() },
            ]
        );
    }

    #[test]
    fn circle_records_as_oval() {
        let mut c = Canvas::new();
        c.draw_circle(Offset::new(10.0, 20.0), 5.0, &red());
        assert_eq!(
            c.finish().ops(),
            &[DrawOp::DrawOval {
                rect: Rect::from_ltrb(5.0, 15.0, 15.0, 25.0),
                paint: red(),
            }]
        );
    }

    #[test]
    fn save_count_tracks_saves_and_layers() {
        let mut c = Canvas::new();
        assert_eq!(c.save_count(), 1);
        c.save();
        assert_eq!(c.save_count(), 2);
        c.save_layer(None, 0.5);
        assert_eq!(c.save_count(), 3);
        c.restore();
        assert_eq!(c.save_count(), 2);
        c.restore();
        assert_eq!(c.save_count(), 1);
    }

    #[test]
    fn restore_underflow_is_ignored() {
        let mut c = Canvas::new();
        c.restore();
        c.restore();
        assert_eq!(c.save_count(), 1);
        assert!(c.ops().is_empty());
        c.save();
        c.restore();
        c.restore();
        assert_eq!(c.finish().ops(), &[DrawOp::Save, DrawOp::Restore]);
    }

    #[test]
    fn finish_balances_open_saves() {
        let mut c = Canvas::new();
        c.save();
        c.save_layer(Some(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)), 0.25);
        c.draw_rect(Rect::from_ltwh(0.0, 0.0, 1.0, 1.0), &red());
        let list = c.finish();
        assert_eq!(
            list.ops(),
            &[
                DrawOp::Save,
                DrawOp::SaveLayer {
                    bounds: Some(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)),
                    opacity: 0.25,
                    blend_mode: BlendMode::SrcOver,
                },
                DrawOp::DrawRect {
                    rect: Rect::from_ltwh(0.0, 0.0, 1.0, 1.0),
                    paint: red(),
                },
                DrawOp::Restore,
                DrawOp::Restore,
            ]
        );
    }

    #[test]
    fn restore_to_count() {
        let mut c = Canvas::new();
        c.save();
        let count = c.save_count();
        c.save();
        c.save_layer(None, 1.0);
        assert_eq!(c.save_count(), 4);
        c.restore_to_count(count);
        assert_eq!(c.save_count(), 2);
        // Restoring to a higher count does nothing.
        c.restore_to_count(5);
        assert_eq!(c.save_count(), 2);
        // Zero is treated as one.
        c.restore_to_count(0);
        assert_eq!(c.save_count(), 1);
        let restores = c
            .finish()
            .ops()
            .iter()
            .filter(|op| **op == DrawOp::Restore)
            .count();
        assert_eq!(restores, 3);
    }

    #[test]
    fn nested_display_lists_share_or_move() {
        let mut inner = Canvas::new();
        inner.draw_rect(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0), &red());
        let shared = Arc::new(inner.finish());

        let mut c = Canvas::new();
        c.draw_display_list(Arc::clone(&shared));
        c.translate(20.0, 0.0);
        c.draw_display_list((*shared).clone());
        let list = c.finish();
        assert_eq!(list.len(), 3);
        let DrawOp::DrawDisplayList(first) = &list.ops()[0] else {
            panic!("expected a nested display list");
        };
        assert!(Arc::ptr_eq(first, &shared));
        assert_eq!(list.ops()[2], DrawOp::DrawDisplayList(Arc::clone(&shared)));
        assert_eq!(list.bounds(), Rect::from_ltrb(0.0, 0.0, 30.0, 10.0));
    }

    #[test]
    fn recorded_bounds_end_to_end() {
        let mut c = Canvas::new();
        c.save();
        c.translate(50.0, 50.0);
        c.scale(2.0, 2.0);
        c.clip_rect(Rect::from_ltwh(0.0, 0.0, 10.0, 10.0));
        c.draw_circle(Offset::new(10.0, 10.0), 10.0, &red());
        c.restore();
        c.draw_rect(
            Rect::from_ltwh(0.0, 0.0, 5.0, 5.0),
            &Paint::stroke(Color::BLACK, 2.0),
        );
        let list = c.finish();
        assert_eq!(list.bounds(), Rect::from_ltrb(-1.0, -1.0, 70.0, 70.0));
    }

    #[test]
    fn layer_variants_record_blend_modes() {
        let mut c = Canvas::new();
        c.save_layer_with_blend(None, 0.5, BlendMode::Multiply);
        c.save_layer_with_paint(
            Some(unit()),
            &Paint::fill(Color::RED.with_alpha(0.25)).with_blend_mode(BlendMode::Screen),
        );
        assert_eq!(c.save_count(), 3);
        assert_eq!(
            c.finish().ops(),
            &[
                DrawOp::SaveLayer {
                    bounds: None,
                    opacity: 0.5,
                    blend_mode: BlendMode::Multiply,
                },
                DrawOp::SaveLayer {
                    bounds: Some(unit()),
                    opacity: 0.25,
                    blend_mode: BlendMode::Screen,
                },
                DrawOp::Restore,
                DrawOp::Restore,
            ]
        );
    }

    fn unit() -> Rect {
        Rect::from_ltwh(0.0, 0.0, 10.0, 10.0)
    }

    #[test]
    fn records_new_ops() {
        let outer = RRect::from_rect_and_radius(unit(), Radius::circular(3.0));
        let inner = RRect::from_rect_and_radius(Rect::from_ltwh(2.0, 2.0, 6.0, 6.0), Radius::circular(1.0));
        let image = Image::new(1, 1, vec![255u8; 4]).unwrap();
        let mut path = Path::new();
        path.add_rect(unit());
        let blurred = red().with_mask_blur(2.0);

        let mut c = Canvas::new();
        c.draw_paint(&blurred);
        c.draw_color(Color::BLUE, BlendMode::Multiply);
        c.draw_drrect(outer, inner, &red());
        c.draw_arc(unit(), 0.5, 1.0, true, &red());
        c.draw_shadow(&path, Color::BLACK, 4.0, false);
        c.draw_image(&image, Offset::new(3.0, 4.0), &red());
        c.draw_image_rect(&image, Rect::from_ltwh(0.0, 0.0, 1.0, 1.0), unit(), &red());
        assert_eq!(
            c.finish().ops(),
            &[
                DrawOp::DrawPaint { paint: blurred },
                DrawOp::DrawPaint {
                    paint: Paint::fill(Color::BLUE).with_blend_mode(BlendMode::Multiply),
                },
                DrawOp::DrawDRRect {
                    outer,
                    inner,
                    paint: red(),
                },
                DrawOp::DrawArc {
                    rect: unit(),
                    start_angle: 0.5,
                    sweep_angle: 1.0,
                    use_center: true,
                    paint: red(),
                },
                DrawOp::DrawShadow {
                    path,
                    color: Color::BLACK,
                    elevation: 4.0,
                    transparent_occluder: false,
                },
                DrawOp::DrawImage {
                    image: image.clone(),
                    offset: Offset::new(3.0, 4.0),
                    paint: red(),
                },
                DrawOp::DrawImageRect {
                    image,
                    src: Rect::from_ltwh(0.0, 0.0, 1.0, 1.0),
                    dst: unit(),
                    paint: red(),
                },
            ]
        );
    }

    #[test]
    fn empty_canvas_finishes_empty() {
        let list = Canvas::new().finish();
        assert!(list.is_empty());
        assert_eq!(list, DisplayList::new());
        assert_eq!(Canvas::default(), Canvas::new());
    }
}
