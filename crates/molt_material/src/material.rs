//! Material surfaces. Flutter's `Material`, `MaterialInkController`,
//! `InkFeature`, `ElevationOverlay` and the physical shape it paints.

use std::fmt;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use molt_core::{Affine, BorderRadius, BoxConstraints, Clip, Color, Offset, Rect, Size};
use molt_paint::{BorderSide, Canvas, Paint};
use molt_render::objects::proxy;
use molt_render::{
    BaselineCtx, Dirty, HitTestCtx, IntrinsicCtx, LayoutCtx, PaintCtx, RenderId, RenderObject, RenderTree,
    TextBaseline,
};
use molt_text::TextStyle;
use molt_widgets::{
    BuildCx, BuildOwner, Children, DefaultTextStyle, ElementId, InheritedWidget, IntoWidget, RenderMut,
    RenderObjectWidget, SizedBox, State, StatefulWidget, Widget,
};

use crate::shape::MaterialShape;
use crate::theme::Theme;

static NEXT_INK_FEATURE_ID: AtomicU64 = AtomicU64::new(1);

/// Identifies an [`InkFeature`] registered with a [`MaterialInkController`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InkFeatureId(u64);

impl InkFeatureId {
    /// Allocates a fresh unique id.
    pub fn new() -> Self {
        Self(NEXT_INK_FEATURE_ID.fetch_add(1, Ordering::Relaxed))
    }
}

impl Default for InkFeatureId {
    fn default() -> Self {
        Self::new()
    }
}

/// Paints an ink effect in the coordinate space of its `reference_box`
/// (`(0, 0)` to `reference_box_size`).
///
/// The enclosing [`Material`] clips the canvas to its own shape and applies
/// the transform from `reference_box` to the `Material` before calling
/// [`paint`](Self::paint).
pub trait InkFeaturePainter: fmt::Debug {
    /// Draws the ink effect into `canvas` in the reference box's local
    /// coordinates.
    fn paint(&self, canvas: &mut Canvas, reference_box_size: Size);
}

/// One ink effect registered with a [`Material`] to paint on its surface.
/// Flutter's `InkFeature`.
#[derive(Clone, Debug)]
pub struct InkFeature {
    /// Unique identifier for replacing or removing this feature.
    pub id: InkFeatureId,
    /// The render object whose local coordinate space [`painter`](Self::painter)
    /// draws in. Flutter's `InkFeature.referenceBox`.
    pub reference_box: RenderId,
    /// Draws the ink effect in `reference_box`'s local coordinates.
    pub painter: Rc<dyn InkFeaturePainter>,
}

impl InkFeature {
    /// Creates an ink feature with `id`, `reference_box`, and `painter`.
    pub fn new(id: InkFeatureId, reference_box: RenderId, painter: Rc<dyn InkFeaturePainter>) -> Self {
        Self {
            id,
            reference_box,
            painter,
        }
    }
}

/// A copyable handle to a [`Material`]'s ink surface. Flutter's
/// `MaterialInkController`, obtained with [`Material::of`],
/// [`Material::maybe_of`], or [`Material::of_element`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaterialInkController {
    element: ElementId,
}

impl MaterialInkController {
    /// The [`Material`] element this controller refers to.
    pub fn element(&self) -> ElementId {
        self.element
    }

    /// The [`RenderMaterialShape`] render id for this [`Material`], if
    /// mounted.
    pub fn render_id(&self, owner: &BuildOwner) -> Option<RenderId> {
        owner.render_object_of(self.element)
    }

    /// The [`Material`]'s current background color. Flutter's
    /// `MaterialInkController.color`.
    pub fn color(&self, owner: &BuildOwner) -> Option<Color> {
        let render_id = self.render_id(owner)?;
        owner
            .render_tree()
            .object::<RenderMaterialShape>(render_id)
            .map(|r| r.color)
    }

    /// Registers or replaces `feature` on this [`Material`] and marks it
    /// dirty for repaint.
    ///
    /// Returns `false` without mutating if the [`Material`] is unmounted or
    /// `feature.reference_box` is not a live descendant of this `Material`'s
    /// render object. Any stale features from unmounted or moved descendants
    /// are pruned at the same time.
    pub fn set_feature(&self, owner: &mut BuildOwner, feature: InkFeature) -> bool {
        let Some(render_id) = owner.render_object_of(self.element) else {
            return false;
        };
        if !is_live_descendant(owner.render_tree(), feature.reference_box, render_id) {
            return false;
        }
        let stale = stale_feature_ids(owner.render_tree(), render_id);
        owner
            .render_tree_mut()
            .update_paint_only::<RenderMaterialShape>(render_id, |r| {
                if !stale.is_empty() {
                    r.ink_features.retain(|f| !stale.contains(&f.id));
                }
                if let Some(existing) = r.ink_features.iter_mut().find(|f| f.id == feature.id) {
                    *existing = feature;
                } else {
                    r.ink_features.push(feature);
                }
            })
    }

    /// Removes the ink feature with `id` from this [`Material`] and marks it
    /// dirty for repaint if it was present (or if stale features were pruned).
    /// Returns whether `id` was removed.
    pub fn remove_feature(&self, owner: &mut BuildOwner, id: InkFeatureId) -> bool {
        let Some(render_id) = owner.render_object_of(self.element) else {
            return false;
        };
        let stale = stale_feature_ids(owner.render_tree(), render_id);
        let mut removed = false;
        owner
            .render_tree_mut()
            .update_with::<RenderMaterialShape>(render_id, |r| {
                let before = r.ink_features.len();
                r.ink_features.retain(|f| {
                    if f.id == id {
                        removed = true;
                        false
                    } else {
                        !stale.contains(&f.id)
                    }
                });
                if r.ink_features.len() == before {
                    Dirty::None
                } else {
                    Dirty::Paint
                }
            });
        removed
    }

    /// Marks this [`Material`]'s render object dirty for repaint. Flutter's
    /// `MaterialInkController.markNeedsPaint`.
    pub fn mark_needs_paint(&self, owner: &mut BuildOwner) -> bool {
        let Some(render_id) = owner.render_object_of(self.element) else {
            return false;
        };
        owner.render_tree_mut().mark_needs_paint(render_id);
        true
    }

    /// Number of live descendant ink features currently registered on this
    /// [`Material`].
    pub fn active_feature_count(&self, owner: &BuildOwner) -> usize {
        let Some(render_id) = owner.render_object_of(self.element) else {
            return 0;
        };
        let tree = owner.render_tree();
        tree.object::<RenderMaterialShape>(render_id).map_or(0, |r| {
            r.ink_features
                .iter()
                .filter(|f| is_live_descendant(tree, f.reference_box, render_id))
                .count()
        })
    }

    /// Removes any ink features whose `reference_box` has been unmounted or
    /// moved outside this [`Material`], returning how many were pruned.
    pub fn prune_dead_features(&self, owner: &mut BuildOwner) -> usize {
        let Some(render_id) = owner.render_object_of(self.element) else {
            return 0;
        };
        prune_dead_on_render(owner.render_tree_mut(), render_id)
    }
}

/// Removes ink features on `render_id` whose `reference_box` is no longer a
/// live descendant, marking `render_id` dirty for repaint if any were
/// removed.
fn prune_dead_on_render(tree: &mut RenderTree, render_id: RenderId) -> usize {
    let stale = stale_feature_ids(tree, render_id);
    if stale.is_empty() {
        return 0;
    }
    let mut pruned = 0;
    tree.update_with::<RenderMaterialShape>(render_id, |r| {
        let before = r.ink_features.len();
        r.ink_features.retain(|f| !stale.contains(&f.id));
        pruned = before - r.ink_features.len();
        if pruned > 0 { Dirty::Paint } else { Dirty::None }
    });
    pruned
}

/// Whether `node` is alive in `tree` and is `ancestor` or a descendant of
/// `ancestor`.
fn is_live_descendant(tree: &RenderTree, node: RenderId, ancestor: RenderId) -> bool {
    if !tree.contains(node) || !tree.contains(ancestor) {
        return false;
    }
    let mut current = Some(node);
    while let Some(id) = current {
        if id == ancestor {
            return true;
        }
        current = tree.parent(id);
    }
    false
}

/// Collects ids of ink features on `material_render` whose `reference_box` is
/// no longer a live descendant.
fn stale_feature_ids(tree: &RenderTree, material_render: RenderId) -> Vec<InkFeatureId> {
    let Some(shape) = tree.object::<RenderMaterialShape>(material_render) else {
        return Vec::new();
    };
    shape
        .ink_features
        .iter()
        .filter(|f| !is_live_descendant(tree, f.reference_box, material_render))
        .map(|f| f.id)
        .collect()
}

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

/// Paints a shape with an elevation shadow, a fill, registered ink features,
/// and an outline; clips ink (and optionally its child) to the shape and
/// absorbs hits inside it when [`absorb_hit_test`](Self::absorb_hit_test) is
/// set. The render object behind [`Material`], combining Flutter's
/// `RenderPhysicalShape`, `RenderInkFeatures`, and border painter.
#[derive(Clone, Debug)]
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
    /// Whether hits inside `shape` are absorbed by this surface (`false` for
    /// [`MaterialType::Transparency`]).
    pub absorb_hit_test: bool,
    /// Active ink features painted on this surface beneath its children.
    ink_features: Vec<InkFeature>,
}

impl RenderMaterialShape {
    /// Registered ink features on this surface.
    pub fn ink_features(&self) -> &[InkFeature] {
        &self.ink_features
    }

    fn config_eq(&self, other: &Self) -> bool {
        self.shape == other.shape
            && self.side == other.side
            && self.color == other.color
            && self.shadow_color == other.shadow_color
            && self.elevation == other.elevation
            && self.clip_behavior == other.clip_behavior
            && self.absorb_hit_test == other.absorb_hit_test
    }

    fn apply_config(&mut self, other: &Self) {
        self.shape = other.shape;
        self.side = other.side;
        self.color = other.color;
        self.shadow_color = other.shadow_color;
        self.elevation = other.elevation;
        self.clip_behavior = other.clip_behavior;
        self.absorb_hit_test = other.absorb_hit_test;
    }

    fn paint_shape(&self, canvas: &mut Canvas, rect: Rect, paint: &Paint) {
        match self.shape.rrect(rect) {
            Some(rounded) => canvas.draw_rrect(rounded, paint),
            None => canvas.draw_oval(MaterialShape::circle(rect), paint),
        }
    }

    fn clip_shape(&self, canvas: &mut Canvas, rect: Rect) {
        match self.shape {
            MaterialShape::Rectangle => canvas.clip_rect(rect),
            _ => match self.shape.rrect(rect) {
                Some(rounded) => canvas.clip_rrect(rounded),
                None => canvas.clip_path(&self.shape.path(rect)),
            },
        }
    }

    fn paint_ink_features(&self, ctx: &mut PaintCtx<'_>, offset: Offset, rect: Rect, clip_to_shape: bool) {
        if self.ink_features.is_empty() {
            return;
        }
        let tree = ctx.tree();
        let self_id = ctx.id();
        let has_live = self
            .ink_features
            .iter()
            .any(|f| is_live_descendant(tree, f.reference_box, self_id));
        if !has_live {
            return;
        }
        if clip_to_shape {
            let canvas = ctx.canvas();
            canvas.save();
            self.clip_shape(canvas, rect);
        }
        for feature in &self.ink_features {
            if !is_live_descendant(tree, feature.reference_box, self_id) {
                continue;
            }
            let Some(ref_size) = tree.size(feature.reference_box) else {
                continue;
            };
            let to_material = tree.transform_to_ancestor(feature.reference_box, Some(self_id));
            let transform = Affine::translate(offset) * to_material;
            let canvas = ctx.canvas();
            canvas.save();
            if transform != Affine::IDENTITY {
                canvas.transform(transform);
            }
            feature.painter.paint(canvas, ref_size);
            canvas.restore();
        }
        if clip_to_shape {
            ctx.canvas().restore();
        }
    }
}

/// Paints the shadow of `shape` in `rect` lifted to `elevation` with
/// [`Canvas::draw_shadow`] on the shape's path (Flutter's
/// `RenderPhysicalShape` does the same). The backend draws the ambient and
/// spot layers of [`molt_paint::shadow_layers`] in the path's own shape, so
/// rounded and circular surfaces get rounded shadows.
pub fn paint_shape_shadow(
    canvas: &mut Canvas,
    shape: MaterialShape,
    rect: Rect,
    color: Color,
    elevation: f64,
) {
    if elevation > 0.0 && color.a > 0.0 {
        canvas.draw_shadow(&shape.path(rect), color, elevation, false);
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
            self.clip_shape(canvas, rect);
            self.paint_ink_features(ctx, offset, rect, false);
            ctx.paint_children(offset);
            ctx.canvas().restore();
        } else {
            self.paint_ink_features(ctx, offset, rect, true);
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
        self.absorb_hit_test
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
        self.config.clone()
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderMaterialShape>) {
        render.paint_if(|r| !r.config_eq(&self.config), |r| r.apply_config(&self.config));
        if render.get().is_some_and(|r| !r.ink_features.is_empty()) {
            let render_id = render.id();
            cx.add_post_build_callback(move |ecx| {
                prune_dead_on_render(ecx.owner_mut().render_tree_mut(), render_id);
            });
        }
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Provides the nearest [`MaterialInkController`] to descendants.
#[derive(Clone, Debug)]
struct MaterialInkScope {
    controller: MaterialInkController,
    child: Widget,
}

impl InheritedWidget for MaterialInkScope {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.controller != old.controller
    }
}

/// A piece of Material: a shaped surface with a color, an elevation shadow,
/// an optional outline, a default text style, and an ink surface for
/// descendant [`InkWell`](crate::InkWell)s. Flutter's `Material`.
///
/// Descendant [`InkWell`](crate::InkWell) widgets locate the nearest
/// `Material` via [`Material::of`] and register [`InkFeature`]s that paint on
/// this surface's canvas beneath its child, clipped to the `Material`'s
/// shape. Changes of elevation and color are not animated (Flutter animates
/// them over 200 ms).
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

    /// The [`MaterialInkController`] of the nearest ancestor [`Material`],
    /// registering a dependency so the caller rebuilds if its nearest
    /// `Material` ancestor changes. Flutter's `Material.maybeOf`.
    pub fn of(cx: &mut BuildCx<'_>) -> Option<MaterialInkController> {
        cx.depend_on::<MaterialInkScope>().map(|s| s.controller)
    }

    /// The [`MaterialInkController`] of the nearest ancestor [`Material`],
    /// without registering a dependency.
    pub fn maybe_of(cx: &BuildCx<'_>) -> Option<MaterialInkController> {
        cx.get_inherited::<MaterialInkScope>().map(|s| s.controller)
    }

    /// The nearest [`Material`] at or above `element`.
    pub fn of_element(owner: &BuildOwner, element: ElementId) -> Option<MaterialInkController> {
        let mut current = Some(element);
        while let Some(e) = current {
            if owner.widget(e).is_some_and(Widget::is::<Material>) {
                return Some(MaterialInkController { element: e });
            }
            current = owner.parent(e);
        }
        None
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

/// The state of a [`Material`].
#[derive(Debug, Default)]
pub struct MaterialState;

impl StatefulWidget for Material {
    type State = MaterialState;

    fn create_state(&self) -> MaterialState {
        MaterialState
    }
}

impl State<Material> for MaterialState {
    fn build(&mut self, widget: &Material, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let style = widget
            .text_style
            .clone()
            .unwrap_or_else(|| theme.text_theme.body_medium.clone());
        let child = widget
            .child
            .clone()
            .unwrap_or_else(|| SizedBox::shrink().into_widget());
        let contents = MaterialInkScope {
            controller: MaterialInkController {
                element: cx.element(),
            },
            child: DefaultTextStyle::new(style, child).into_widget(),
        }
        .into_widget();

        let (color, shadow_color, elevation, side, absorb_hit_test) =
            if widget.kind == MaterialType::Transparency {
                (Color::TRANSPARENT, Color::TRANSPARENT, 0.0, None, false)
            } else {
                let base = widget.color.unwrap_or(match widget.kind {
                    MaterialType::Canvas => theme.canvas_color,
                    MaterialType::Card => theme.color_scheme.surface,
                    _ => Color::TRANSPARENT,
                });
                let color = apply_surface_tint(base, widget.surface_tint_color, widget.elevation);
                (
                    color,
                    widget.shadow_color.unwrap_or(theme.shadow_color),
                    widget.elevation,
                    widget.side,
                    true,
                )
            };

        MaterialShapeBox {
            config: RenderMaterialShape {
                shape: widget.effective_shape(),
                side,
                color,
                shadow_color,
                elevation,
                clip_behavior: widget.clip_behavior,
                absorb_hit_test,
                ink_features: Vec::new(),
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
