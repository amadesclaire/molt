//! Basic widgets: thin wrappers over the render objects of `molt_render`,
//! plus `Container`, composed as in Flutter.

use std::fmt;
use std::rc::Rc;

use molt_core::{
    Affine, Alignment, Axis, BorderRadius, BoxConstraints, Clip, Color, CrossAxisAlignment, EdgeInsets,
    FlexFit, MainAxisAlignment, MainAxisSize, Offset, Rect, Size, StackFit, TextDirection, VerticalDirection,
};
use molt_paint::{BoxDecoration, Path};
use molt_render::{
    DecorationPosition, FlexParentData, RenderClipOval, RenderClipPath, RenderClipRRect, RenderClipRect,
    RenderColoredBox, RenderConstrainedBox, RenderDecoratedBox, RenderFlex, RenderLimitedBox, RenderOpacity,
    RenderPadding, RenderPositionedBox, RenderRepaintBoundary, RenderStack, RenderTransform, StackParentData,
};

use crate::context::BuildCx;
use crate::widget::{
    Children, IntoWidget, ParentDataWidget, RenderMut, RenderObjectWidget, StatelessWidget, Widget,
};

/// Adds a `child` builder method to a widget with an `Option<Widget>`
/// child field.
macro_rules! child_builder {
    ($ty:ident) => {
        impl $ty {
            /// Sets the child.
            pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
                self.child = Some(child.into_widget());
                self
            }
        }
    };
}

/// Implements `RenderObjectWidget::children` for an optional child.
macro_rules! optional_child {
    () => {
        fn children(&self) -> Children<'_> {
            Children::from_option(self.child.as_ref())
        }
    };
}

// ---------------------------------------------------------------------------

/// Insets its child by `padding`. Flutter's `Padding`.
#[derive(Clone, Debug, Default)]
pub struct Padding {
    /// Space around the child.
    pub padding: EdgeInsets,
    /// The child.
    pub child: Option<Widget>,
}

impl Padding {
    /// Padding with no child yet.
    pub fn new(padding: EdgeInsets) -> Self {
        Self { padding, child: None }
    }
}
child_builder!(Padding);

impl RenderObjectWidget for Padding {
    type Render = RenderPadding;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderPadding {
        RenderPadding::new(self.padding)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderPadding>) {
        render.layout_if(|r| r.padding != self.padding, |r| r.padding = self.padding);
    }

    optional_child!();
}

/// Paints its area with a color. Flutter's `ColoredBox`.
#[derive(Clone, Debug, Default)]
pub struct ColoredBox {
    /// The fill color.
    pub color: Color,
    /// The child.
    pub child: Option<Widget>,
}

impl ColoredBox {
    /// A colored box with no child yet.
    pub fn new(color: Color) -> Self {
        Self { color, child: None }
    }
}
child_builder!(ColoredBox);

impl RenderObjectWidget for ColoredBox {
    type Render = RenderColoredBox;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderColoredBox {
        RenderColoredBox::new(self.color)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderColoredBox>) {
        render.paint_if(|r| r.color != self.color, |r| r.color = self.color);
    }

    optional_child!();
}

/// Adds constraints to its child. Flutter's `ConstrainedBox`.
#[derive(Clone, Debug)]
pub struct ConstrainedBox {
    /// The extra constraints.
    pub constraints: BoxConstraints,
    /// The child.
    pub child: Option<Widget>,
}

impl ConstrainedBox {
    /// A constrained box with no child yet.
    pub fn new(constraints: BoxConstraints) -> Self {
        Self {
            constraints,
            child: None,
        }
    }
}
child_builder!(ConstrainedBox);

impl RenderObjectWidget for ConstrainedBox {
    type Render = RenderConstrainedBox;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderConstrainedBox {
        RenderConstrainedBox::new(self.constraints)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderConstrainedBox>) {
        render.layout_if(
            |r| r.additional_constraints != self.constraints,
            |r| r.additional_constraints = self.constraints,
        );
    }

    optional_child!();
}

/// A box of a given size. Flutter's `SizedBox`: a `RenderConstrainedBox`
/// with tight constraints for the given dimensions.
#[derive(Clone, Debug, Default)]
pub struct SizedBox {
    /// The width, or `None` to let the child decide.
    pub width: Option<f64>,
    /// The height, or `None` to let the child decide.
    pub height: Option<f64>,
    /// The child.
    pub child: Option<Widget>,
}

impl SizedBox {
    /// A box of exactly `width` by `height`.
    pub fn new(width: f64, height: f64) -> Self {
        Self {
            width: Some(width),
            height: Some(height),
            child: None,
        }
    }

    /// A box that is only constrained along the given dimensions.
    pub fn from_options(width: Option<f64>, height: Option<f64>) -> Self {
        Self {
            width,
            height,
            child: None,
        }
    }

    /// A box of zero size. Flutter's `SizedBox.shrink`.
    pub fn shrink() -> Self {
        Self::new(0.0, 0.0)
    }

    /// A box as large as its parent allows. Flutter's `SizedBox.expand`.
    pub fn expand() -> Self {
        Self::new(f64::INFINITY, f64::INFINITY)
    }

    /// A square box. Flutter's `SizedBox.square`.
    pub fn square(dimension: f64) -> Self {
        Self::new(dimension, dimension)
    }

    /// A box of the given size. Flutter's `SizedBox.fromSize`.
    pub fn from_size(size: Size) -> Self {
        Self::new(size.width, size.height)
    }

    fn constraints(&self) -> BoxConstraints {
        BoxConstraints::tight_for(self.width, self.height)
    }
}
child_builder!(SizedBox);

impl RenderObjectWidget for SizedBox {
    type Render = RenderConstrainedBox;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderConstrainedBox {
        RenderConstrainedBox::new(self.constraints())
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderConstrainedBox>) {
        let constraints = self.constraints();
        render.layout_if(
            |r| r.additional_constraints != constraints,
            |r| r.additional_constraints = constraints,
        );
    }

    optional_child!();
}

/// Limits its child's size only when the incoming constraints are
/// unbounded. Flutter's `LimitedBox`.
#[derive(Clone, Debug)]
pub struct LimitedBox {
    /// Width limit used when the incoming max width is unbounded.
    pub max_width: f64,
    /// Height limit used when the incoming max height is unbounded.
    pub max_height: f64,
    /// The child.
    pub child: Option<Widget>,
}

impl LimitedBox {
    /// A limited box with no child yet.
    pub fn new(max_width: f64, max_height: f64) -> Self {
        Self {
            max_width,
            max_height,
            child: None,
        }
    }
}
child_builder!(LimitedBox);

impl RenderObjectWidget for LimitedBox {
    type Render = RenderLimitedBox;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderLimitedBox {
        RenderLimitedBox::new(self.max_width, self.max_height)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderLimitedBox>) {
        render.layout_if(
            |r| r.max_width != self.max_width || r.max_height != self.max_height,
            |r| {
                r.max_width = self.max_width;
                r.max_height = self.max_height;
            },
        );
    }

    optional_child!();
}

/// Records its subtree into its own cached display list. Flutter's
/// `RepaintBoundary`.
#[derive(Clone, Debug, Default)]
pub struct RepaintBoundary {
    /// The child.
    pub child: Option<Widget>,
}

impl RepaintBoundary {
    /// A boundary around `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: Some(child.into_widget()),
        }
    }
}

impl RenderObjectWidget for RepaintBoundary {
    type Render = RenderRepaintBoundary;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderRepaintBoundary {
        RenderRepaintBoundary::new()
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        _render: &mut RenderMut<'_, RenderRepaintBoundary>,
    ) {
    }

    optional_child!();
}

/// Positions its child by an alignment, optionally sizing itself as a
/// multiple of the child. Flutter's `Align`.
#[derive(Clone, Debug)]
pub struct Align {
    /// Where the child goes.
    pub alignment: Alignment,
    /// Own width as a multiple of the child's, or `None` to expand.
    pub width_factor: Option<f64>,
    /// Own height as a multiple of the child's, or `None` to expand.
    pub height_factor: Option<f64>,
    /// The child.
    pub child: Option<Widget>,
}

impl Align {
    /// An align with no child yet.
    pub fn new(alignment: Alignment) -> Self {
        Self {
            alignment,
            width_factor: None,
            height_factor: None,
            child: None,
        }
    }

    /// Sets the size factors.
    pub fn factors(mut self, width_factor: Option<f64>, height_factor: Option<f64>) -> Self {
        self.width_factor = width_factor;
        self.height_factor = height_factor;
        self
    }
}
child_builder!(Align);

impl RenderObjectWidget for Align {
    type Render = RenderPositionedBox;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderPositionedBox {
        RenderPositionedBox::new(self.alignment).with_factors(self.width_factor, self.height_factor)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderPositionedBox>) {
        render.layout_if(
            |r| {
                r.alignment != self.alignment
                    || r.width_factor != self.width_factor
                    || r.height_factor != self.height_factor
            },
            |r| {
                r.alignment = self.alignment;
                r.width_factor = self.width_factor;
                r.height_factor = self.height_factor;
            },
        );
    }

    optional_child!();
}

/// Centers its child. Flutter's `Center`: an [`Align`] with
/// [`Alignment::CENTER`].
#[derive(Clone, Debug, Default)]
pub struct Center {
    /// Own width as a multiple of the child's, or `None` to expand.
    pub width_factor: Option<f64>,
    /// Own height as a multiple of the child's, or `None` to expand.
    pub height_factor: Option<f64>,
    /// The child.
    pub child: Option<Widget>,
}

impl Center {
    /// A center with no child yet.
    pub fn new() -> Self {
        Self::default()
    }
}
child_builder!(Center);

impl RenderObjectWidget for Center {
    type Render = RenderPositionedBox;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderPositionedBox {
        RenderPositionedBox::center().with_factors(self.width_factor, self.height_factor)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderPositionedBox>) {
        render.layout_if(
            |r| {
                r.alignment != Alignment::CENTER
                    || r.width_factor != self.width_factor
                    || r.height_factor != self.height_factor
            },
            |r| {
                r.alignment = Alignment::CENTER;
                r.width_factor = self.width_factor;
                r.height_factor = self.height_factor;
            },
        );
    }

    optional_child!();
}

/// Paints a [`BoxDecoration`] behind or in front of its child. Flutter's
/// `DecoratedBox`.
#[derive(Clone, Debug, Default)]
pub struct DecoratedBox {
    /// What to paint.
    pub decoration: BoxDecoration,
    /// Behind or in front of the child.
    pub position: DecorationPosition,
    /// The child.
    pub child: Option<Widget>,
}

impl DecoratedBox {
    /// A background decoration with no child yet.
    pub fn new(decoration: BoxDecoration) -> Self {
        Self {
            decoration,
            position: DecorationPosition::Background,
            child: None,
        }
    }

    /// Sets the position.
    pub fn position(mut self, position: DecorationPosition) -> Self {
        self.position = position;
        self
    }
}
child_builder!(DecoratedBox);

impl RenderObjectWidget for DecoratedBox {
    type Render = RenderDecoratedBox;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderDecoratedBox {
        RenderDecoratedBox::new(self.decoration.clone(), self.position)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderDecoratedBox>) {
        render.paint_if(
            |r| r.decoration != self.decoration || r.position != self.position,
            |r| {
                r.decoration.clone_from(&self.decoration);
                r.position = self.position;
            },
        );
    }

    optional_child!();
}

/// Paints its child with partial opacity. Flutter's `Opacity`.
#[derive(Clone, Debug)]
pub struct Opacity {
    /// From 0 (invisible) to 1 (opaque).
    pub opacity: f64,
    /// The child.
    pub child: Option<Widget>,
}

impl Opacity {
    /// An opacity with no child yet.
    pub fn new(opacity: f64) -> Self {
        Self { opacity, child: None }
    }
}
child_builder!(Opacity);

impl RenderObjectWidget for Opacity {
    type Render = RenderOpacity;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderOpacity {
        RenderOpacity::new(self.opacity)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderOpacity>) {
        render.paint_if(|r| r.opacity != self.opacity, |r| r.opacity = self.opacity);
    }

    optional_child!();
}

/// Clips its child to its bounds. Flutter's `ClipRect`.
#[derive(Clone, Debug)]
pub struct ClipRect {
    /// How to clip.
    pub clip_behavior: Clip,
    /// The child.
    pub child: Option<Widget>,
}

impl ClipRect {
    /// A hard-edge clip with no child yet.
    pub fn new() -> Self {
        Self {
            clip_behavior: Clip::HardEdge,
            child: None,
        }
    }
}

impl Default for ClipRect {
    fn default() -> Self {
        Self::new()
    }
}
child_builder!(ClipRect);

impl RenderObjectWidget for ClipRect {
    type Render = RenderClipRect;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderClipRect {
        RenderClipRect::new(self.clip_behavior)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderClipRect>) {
        render.paint_if(
            |r| r.clip_behavior != self.clip_behavior,
            |r| r.clip_behavior = self.clip_behavior,
        );
    }

    optional_child!();
}

/// Clips its child to a rounded rectangle. Flutter's `ClipRRect`.
#[derive(Clone, Debug)]
pub struct ClipRRect {
    /// The corner radii.
    pub border_radius: BorderRadius,
    /// How to clip.
    pub clip_behavior: Clip,
    /// The child.
    pub child: Option<Widget>,
}

impl ClipRRect {
    /// An anti-aliased clip with no child yet.
    pub fn new(border_radius: BorderRadius) -> Self {
        Self {
            border_radius,
            clip_behavior: Clip::AntiAlias,
            child: None,
        }
    }
}
child_builder!(ClipRRect);

impl RenderObjectWidget for ClipRRect {
    type Render = RenderClipRRect;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderClipRRect {
        RenderClipRRect::new(self.border_radius, self.clip_behavior)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderClipRRect>) {
        render.paint_if(
            |r| r.border_radius != self.border_radius || r.clip_behavior != self.clip_behavior,
            |r| {
                r.border_radius = self.border_radius;
                r.clip_behavior = self.clip_behavior;
            },
        );
    }

    optional_child!();
}

/// Clips its child to the oval inscribed in its bounds. Flutter's
/// `ClipOval`.
#[derive(Clone, Debug)]
pub struct ClipOval {
    /// How to clip.
    pub clip_behavior: Clip,
    /// The child.
    pub child: Option<Widget>,
}

impl ClipOval {
    /// An anti-aliased clip with no child yet.
    pub fn new() -> Self {
        Self {
            clip_behavior: Clip::AntiAlias,
            child: None,
        }
    }
}

impl Default for ClipOval {
    fn default() -> Self {
        Self::new()
    }
}
child_builder!(ClipOval);

impl RenderObjectWidget for ClipOval {
    type Render = RenderClipOval;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderClipOval {
        RenderClipOval::new(self.clip_behavior)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderClipOval>) {
        render.paint_if(
            |r| r.clip_behavior != self.clip_behavior,
            |r| r.clip_behavior = self.clip_behavior,
        );
    }

    optional_child!();
}

/// Clips its child to a path computed from its size. Flutter's `ClipPath`.
///
/// The clipper is compared by `Rc` identity: a new closure replaces the
/// render object's clipper and repaints.
#[derive(Clone)]
pub struct ClipPath {
    /// Computes the clip path for a size.
    pub clipper: Rc<dyn Fn(Size) -> Path>,
    /// How to clip.
    pub clip_behavior: Clip,
    /// The child.
    pub child: Option<Widget>,
}

impl ClipPath {
    /// An anti-aliased clip with no child yet.
    pub fn new(clipper: impl Fn(Size) -> Path + 'static) -> Self {
        Self {
            clipper: Rc::new(clipper),
            clip_behavior: Clip::AntiAlias,
            child: None,
        }
    }
}
child_builder!(ClipPath);

impl fmt::Debug for ClipPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipPath")
            .field("clip_behavior", &self.clip_behavior)
            .field("child", &self.child)
            .finish_non_exhaustive()
    }
}

impl RenderObjectWidget for ClipPath {
    type Render = RenderClipPath;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderClipPath {
        let clipper = Rc::clone(&self.clipper);
        RenderClipPath::new(move |size| clipper(size), self.clip_behavior)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderClipPath>) {
        // The render object stores a boxed closure, which cannot be compared,
        // so the clipper is always replaced.
        let clipper = Rc::clone(&self.clipper);
        render.paint(|r| {
            r.clipper = Box::new(move |size| clipper(size));
            r.clip_behavior = self.clip_behavior;
        });
    }

    optional_child!();
}

/// Applies a transform to its child when painting and hit testing.
/// Flutter's `Transform`.
#[derive(Clone, Debug)]
pub struct Transform {
    /// The transform.
    pub transform: Affine,
    /// Pivot offset in the box's coordinates.
    pub origin: Option<Offset>,
    /// Pivot point relative to the box's size.
    pub alignment: Option<Alignment>,
    /// Whether hit tests are mapped through the transform.
    pub transform_hit_tests: bool,
    /// The child.
    pub child: Option<Widget>,
}

impl Transform {
    /// A transform about the top-left corner, with no child yet.
    pub fn new(transform: Affine) -> Self {
        Self {
            transform,
            origin: None,
            alignment: None,
            transform_hit_tests: true,
            child: None,
        }
    }

    /// Sets the pivot alignment.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = Some(alignment);
        self
    }

    /// Sets the pivot origin.
    pub fn origin(mut self, origin: Offset) -> Self {
        self.origin = Some(origin);
        self
    }

    fn render(&self) -> RenderTransform {
        RenderTransform {
            transform: self.transform,
            origin: self.origin,
            alignment: self.alignment,
            transform_hit_tests: self.transform_hit_tests,
        }
    }
}
child_builder!(Transform);

impl RenderObjectWidget for Transform {
    type Render = RenderTransform;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderTransform {
        self.render()
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderTransform>) {
        let new = self.render();
        // Flutter's RenderTransform setters only repaint: the transform does
        // not affect layout.
        render.paint_if(|r| *r != new, |r| *r = new);
    }

    optional_child!();
}

// ---------------------------------------------------------------------------
// Flex.

/// Lays out its children in a row or column. Flutter's `Flex`.
#[derive(Clone, Debug)]
pub struct Flex {
    /// The main axis.
    pub direction: Axis,
    /// How children are placed along the main axis.
    pub main_axis_alignment: MainAxisAlignment,
    /// Whether to take as much main-axis space as allowed or only what the
    /// children need.
    pub main_axis_size: MainAxisSize,
    /// How children are placed along the cross axis.
    pub cross_axis_alignment: CrossAxisAlignment,
    /// Resolves start and end horizontally.
    pub text_direction: TextDirection,
    /// Resolves start and end vertically.
    pub vertical_direction: VerticalDirection,
    /// Space between children.
    pub spacing: f64,
    /// How overflow is clipped.
    pub clip_behavior: Clip,
    /// The children, in order.
    pub children: Vec<Widget>,
}

impl Flex {
    /// A flex with Flutter's defaults and no children.
    pub fn new(direction: Axis) -> Self {
        let defaults = RenderFlex::new(direction);
        Self {
            direction,
            main_axis_alignment: defaults.main_axis_alignment,
            main_axis_size: defaults.main_axis_size,
            cross_axis_alignment: defaults.cross_axis_alignment,
            text_direction: defaults.text_direction,
            vertical_direction: defaults.vertical_direction,
            spacing: defaults.spacing,
            clip_behavior: defaults.clip_behavior,
            children: Vec::new(),
        }
    }

    /// Sets the children.
    pub fn children(mut self, children: impl IntoIterator<Item = Widget>) -> Self {
        self.children = children.into_iter().collect();
        self
    }

    /// Appends a child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.children.push(child.into_widget());
        self
    }

    /// Sets the main axis alignment.
    pub fn main_axis_alignment(mut self, value: MainAxisAlignment) -> Self {
        self.main_axis_alignment = value;
        self
    }

    /// Sets the main axis size.
    pub fn main_axis_size(mut self, value: MainAxisSize) -> Self {
        self.main_axis_size = value;
        self
    }

    /// Sets the cross axis alignment.
    pub fn cross_axis_alignment(mut self, value: CrossAxisAlignment) -> Self {
        self.cross_axis_alignment = value;
        self
    }

    /// Sets the spacing between children.
    pub fn spacing(mut self, value: f64) -> Self {
        self.spacing = value;
        self
    }

    fn render(&self) -> RenderFlex {
        let mut render = RenderFlex::new(self.direction);
        render.main_axis_alignment = self.main_axis_alignment;
        render.main_axis_size = self.main_axis_size;
        render.cross_axis_alignment = self.cross_axis_alignment;
        render.text_direction = self.text_direction;
        render.vertical_direction = self.vertical_direction;
        render.spacing = self.spacing;
        render.clip_behavior = self.clip_behavior;
        render
    }
}

impl RenderObjectWidget for Flex {
    type Render = RenderFlex;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderFlex {
        self.render()
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderFlex>) {
        let differs = |r: &RenderFlex| {
            r.direction != self.direction
                || r.main_axis_alignment != self.main_axis_alignment
                || r.main_axis_size != self.main_axis_size
                || r.cross_axis_alignment != self.cross_axis_alignment
                || r.text_direction != self.text_direction
                || r.vertical_direction != self.vertical_direction
                || r.spacing != self.spacing
        };
        render.layout_if(differs, |r| {
            r.direction = self.direction;
            r.main_axis_alignment = self.main_axis_alignment;
            r.main_axis_size = self.main_axis_size;
            r.cross_axis_alignment = self.cross_axis_alignment;
            r.text_direction = self.text_direction;
            r.vertical_direction = self.vertical_direction;
            r.spacing = self.spacing;
        });
        render.paint_if(
            |r| r.clip_behavior != self.clip_behavior,
            |r| r.clip_behavior = self.clip_behavior,
        );
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.children)
    }
}

/// A horizontal [`Flex`]. Flutter's `Row`.
#[derive(Debug)]
pub struct Row;

impl Row {
    /// A row holding `children`.
    #[allow(clippy::new_ret_no_self)] // Flutter's `Row` is a configured `Flex`.
    pub fn new(children: impl IntoIterator<Item = Widget>) -> Flex {
        Flex::new(Axis::Horizontal).children(children)
    }
}

/// A vertical [`Flex`]. Flutter's `Column`.
#[derive(Debug)]
pub struct Column;

impl Column {
    /// A column holding `children`.
    #[allow(clippy::new_ret_no_self)] // Flutter's `Column` is a configured `Flex`.
    pub fn new(children: impl IntoIterator<Item = Widget>) -> Flex {
        Flex::new(Axis::Vertical).children(children)
    }
}

/// Gives its child a share of a flex's free space, which it may not fill.
/// Flutter's `Flexible`. Must sit directly in a [`Flex`] (components in
/// between are fine).
#[derive(Clone, Debug)]
pub struct Flexible {
    /// The share of free space.
    pub flex: f64,
    /// Whether the child must fill its share.
    pub fit: FlexFit,
    /// The child.
    pub child: Widget,
}

impl Flexible {
    /// A loose flexible child with flex 1.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            flex: 1.0,
            fit: FlexFit::Loose,
            child: child.into_widget(),
        }
    }

    /// Sets the flex factor.
    pub fn flex(mut self, flex: f64) -> Self {
        self.flex = flex;
        self
    }

    /// Sets the fit.
    pub fn fit(mut self, fit: FlexFit) -> Self {
        self.fit = fit;
        self
    }
}

impl ParentDataWidget for Flexible {
    type Data = FlexParentData;

    fn child(&self) -> &Widget {
        &self.child
    }

    fn parent_data(&self) -> FlexParentData {
        FlexParentData::new(self.flex, self.fit)
    }
}

/// Makes its child fill a share of a flex's free space. Flutter's
/// `Expanded`.
#[derive(Clone, Debug)]
pub struct Expanded {
    /// The share of free space.
    pub flex: f64,
    /// The child.
    pub child: Widget,
}

impl Expanded {
    /// An expanded child with flex 1.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            flex: 1.0,
            child: child.into_widget(),
        }
    }

    /// Sets the flex factor.
    pub fn flex(mut self, flex: f64) -> Self {
        self.flex = flex;
        self
    }
}

impl ParentDataWidget for Expanded {
    type Data = FlexParentData;

    fn child(&self) -> &Widget {
        &self.child
    }

    fn parent_data(&self) -> FlexParentData {
        FlexParentData::tight(self.flex)
    }
}

/// Empty space taking a share of a flex's free space. Flutter's `Spacer`.
#[derive(Clone, Debug)]
pub struct Spacer {
    /// The share of free space.
    pub flex: f64,
}

impl Spacer {
    /// A spacer with flex 1.
    pub fn new() -> Self {
        Self { flex: 1.0 }
    }
}

impl Default for Spacer {
    fn default() -> Self {
        Self::new()
    }
}

impl StatelessWidget for Spacer {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        Expanded::new(SizedBox::shrink()).flex(self.flex).into_widget()
    }
}

// ---------------------------------------------------------------------------
// Stack.

/// Stacks its children on top of each other, first at the back. Flutter's
/// `Stack`.
#[derive(Clone, Debug)]
pub struct Stack {
    /// Where non-positioned children go.
    pub alignment: Alignment,
    /// How non-positioned children are sized.
    pub fit: StackFit,
    /// How overflow is clipped.
    pub clip_behavior: Clip,
    /// The children, back to front.
    pub children: Vec<Widget>,
}

impl Stack {
    /// A stack with Flutter's defaults holding `children`.
    pub fn new(children: impl IntoIterator<Item = Widget>) -> Self {
        Self {
            alignment: Alignment::TOP_LEFT,
            fit: StackFit::Loose,
            clip_behavior: Clip::HardEdge,
            children: children.into_iter().collect(),
        }
    }

    /// Sets the alignment.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// Sets the fit.
    pub fn fit(mut self, fit: StackFit) -> Self {
        self.fit = fit;
        self
    }
}

impl RenderObjectWidget for Stack {
    type Render = RenderStack;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderStack {
        RenderStack::new(self.alignment, self.fit, self.clip_behavior)
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderStack>) {
        render.layout_if(
            |r| r.alignment != self.alignment || r.fit != self.fit,
            |r| {
                r.alignment = self.alignment;
                r.fit = self.fit;
            },
        );
        render.paint_if(
            |r| r.clip_behavior != self.clip_behavior,
            |r| r.clip_behavior = self.clip_behavior,
        );
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.children)
    }
}

/// Positions a child of a [`Stack`]. Flutter's `Positioned`.
#[derive(Clone, Debug)]
pub struct Positioned {
    /// The edges and size.
    pub data: StackParentData,
    /// The child.
    pub child: Widget,
}

impl Positioned {
    /// A positioned child with nothing set yet.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            data: StackParentData::default(),
            child: child.into_widget(),
        }
    }

    /// Fills the stack. Flutter's `Positioned.fill`.
    pub fn fill<M>(child: impl IntoWidget<M>) -> Self {
        Self::new(child).left(0.0).top(0.0).right(0.0).bottom(0.0)
    }

    /// Sets the left edge.
    pub fn left(mut self, value: f64) -> Self {
        self.data.left = Some(value);
        self
    }

    /// Sets the top edge.
    pub fn top(mut self, value: f64) -> Self {
        self.data.top = Some(value);
        self
    }

    /// Sets the right edge.
    pub fn right(mut self, value: f64) -> Self {
        self.data.right = Some(value);
        self
    }

    /// Sets the bottom edge.
    pub fn bottom(mut self, value: f64) -> Self {
        self.data.bottom = Some(value);
        self
    }

    /// Sets the width.
    pub fn width(mut self, value: f64) -> Self {
        self.data.width = Some(value);
        self
    }

    /// Sets the height.
    pub fn height(mut self, value: f64) -> Self {
        self.data.height = Some(value);
        self
    }
}

impl ParentDataWidget for Positioned {
    type Data = StackParentData;

    fn child(&self) -> &Widget {
        &self.child
    }

    fn parent_data(&self) -> StackParentData {
        self.data
    }
}

// ---------------------------------------------------------------------------
// Container.

/// A convenience widget combining padding, color, decoration, constraints,
/// margin, alignment and transform. Flutter's `Container`, composed the same
/// way in `build`.
#[derive(Clone, Debug, Default)]
pub struct Container {
    /// Aligns the child inside the container.
    pub alignment: Option<Alignment>,
    /// Space inside the decoration, around the child.
    pub padding: Option<EdgeInsets>,
    /// Background color. Cannot be combined with `decoration` in Flutter;
    /// here both are painted, color first.
    pub color: Option<Color>,
    /// Painted behind the child.
    pub decoration: Option<BoxDecoration>,
    /// Painted in front of the child.
    pub foreground_decoration: Option<BoxDecoration>,
    /// Fixed width.
    pub width: Option<f64>,
    /// Fixed height.
    pub height: Option<f64>,
    /// Extra constraints.
    pub constraints: Option<BoxConstraints>,
    /// Space outside the decoration.
    pub margin: Option<EdgeInsets>,
    /// Transform applied to the whole container.
    pub transform: Option<Affine>,
    /// Pivot of the transform.
    pub transform_alignment: Option<Alignment>,
    /// Clips the child to the decoration's shape.
    pub clip_behavior: Clip,
    /// The child.
    pub child: Option<Widget>,
}

impl Container {
    /// An empty container.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the alignment.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = Some(alignment);
        self
    }

    /// Sets the padding.
    pub fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = Some(padding);
        self
    }

    /// Sets the color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Sets the decoration.
    pub fn decoration(mut self, decoration: BoxDecoration) -> Self {
        self.decoration = Some(decoration);
        self
    }

    /// Sets the width.
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(width);
        self
    }

    /// Sets the height.
    pub fn height(mut self, height: f64) -> Self {
        self.height = Some(height);
        self
    }

    /// Sets the constraints.
    pub fn constraints(mut self, constraints: BoxConstraints) -> Self {
        self.constraints = Some(constraints);
        self
    }

    /// Sets the margin.
    pub fn margin(mut self, margin: EdgeInsets) -> Self {
        self.margin = Some(margin);
        self
    }

    /// Sets the transform.
    pub fn transform(mut self, transform: Affine) -> Self {
        self.transform = Some(transform);
        self
    }

    fn effective_constraints(&self) -> Option<BoxConstraints> {
        if self.width.is_none() && self.height.is_none() {
            return self.constraints;
        }
        Some(self.constraints.map_or_else(
            || BoxConstraints::tight_for(self.width, self.height),
            |c| c.tighten(self.width, self.height),
        ))
    }
}
child_builder!(Container);

impl StatelessWidget for Container {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        // Wraps `current` in a widget with an optional `child` field.
        macro_rules! wrap {
            ($current:ident, $widget:expr) => {{
                let mut widget = $widget;
                widget.child = $current.take();
                $current = Some(widget.into_widget());
            }};
        }
        let constraints = self.effective_constraints();
        let mut current = self.child.clone();
        if current.is_none() && !constraints.is_some_and(BoxConstraints::is_tight) {
            current = Some(
                LimitedBox::new(0.0, 0.0)
                    .child(ConstrainedBox::new(BoxConstraints::expand(None, None)))
                    .into_widget(),
            );
        } else if let Some(alignment) = self.alignment {
            wrap!(current, Align::new(alignment));
        }
        let decoration_padding = self.decoration.as_ref().map(BoxDecoration::padding);
        let padding = match (self.padding, decoration_padding) {
            (Some(p), Some(d)) => Some(p + d),
            (p, d) => p.or(d),
        };
        if let Some(padding) = padding {
            wrap!(current, Padding::new(padding));
        }
        if let Some(color) = self.color {
            wrap!(current, ColoredBox::new(color));
        }
        if self.clip_behavior.clips()
            && let Some(decoration) = &self.decoration
        {
            let decoration = decoration.clone();
            let mut clip =
                ClipPath::new(move |size| decoration.clip_path(Rect::from_origin_size(Offset::ZERO, size)));
            clip.clip_behavior = self.clip_behavior;
            wrap!(current, clip);
        }
        if let Some(decoration) = &self.decoration {
            wrap!(current, DecoratedBox::new(decoration.clone()));
        }
        if let Some(decoration) = &self.foreground_decoration {
            wrap!(
                current,
                DecoratedBox::new(decoration.clone()).position(DecorationPosition::Foreground)
            );
        }
        if let Some(constraints) = constraints {
            wrap!(current, ConstrainedBox::new(constraints));
        }
        if let Some(margin) = self.margin {
            wrap!(current, Padding::new(margin));
        }
        if let Some(transform) = self.transform {
            let mut t = Transform::new(transform);
            t.alignment = self.transform_alignment;
            wrap!(current, t);
        }
        // Only reachable with tight constraints, which always wrap.
        current.unwrap_or_else(|| SizedBox::shrink().into_widget())
    }
}
