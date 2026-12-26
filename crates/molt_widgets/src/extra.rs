//! More single- and multi-child wrappers over `molt_render` objects:
//! sizing, fitting, pointer, translation and wrap widgets.

use molt_core::{Alignment, Axis, BoxFit, Clip, Offset, Size, StackFit, TextDirection, VerticalDirection};
use molt_render::{
    RenderAbsorbPointer, RenderAspectRatio, RenderConstrainedOverflowBox, RenderFittedBox,
    RenderFractionalTranslation, RenderFractionallySizedBox, RenderIgnorePointer, RenderIndexedStack,
    RenderIntrinsicHeight, RenderIntrinsicWidth, RenderOffstage, RenderRotatedBox, RenderSizedOverflowBox,
    RenderStack, RenderWrap, WrapAlignment, WrapCrossAlignment,
};

use crate::context::BuildCx;
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, Widget};

/// Defines a single-child widget whose fields mirror fields of its render
/// object of the same names. `$dirty` is `layout_if` or `paint_if`: the
/// dirty flag a change of any field needs.
macro_rules! mirror_widget {
    (
        $(#[$meta:meta])*
        $name:ident => $render:ty, $dirty:ident,
        fields { $( $(#[$fmeta:meta])* $field:ident : $fty:ty ),* $(,)? },
        create($this:ident) $create:expr
    ) => {
        $(#[$meta])*
        #[derive(Clone, Debug)]
        pub struct $name {
            $( $(#[$fmeta])* pub $field: $fty, )*
            /// The child.
            pub child: Option<Widget>,
        }

        impl $name {
            /// Sets the child.
            pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
                self.child = Some(child.into_widget());
                self
            }
        }

        impl RenderObjectWidget for $name {
            type Render = $render;

            fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> $render {
                let $this = self;
                $create
            }

            #[allow(unused_variables)] // The closures ignore `r` for field-less widgets.
            fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, $render>) {
                render.$dirty(
                    |r| false $( || r.$field != self.$field )*,
                    |r| { $( r.$field = self.$field; )* },
                );
            }

            fn children(&self) -> Children<'_> {
                Children::from_option(self.child.as_ref())
            }
        }
    };
}

mirror_widget! {
    /// Sizes its child to an aspect ratio. Flutter's `AspectRatio`.
    AspectRatio => RenderAspectRatio, layout_if,
    fields {
        /// Width divided by height.
        aspect_ratio: f64,
    },
    create(w) RenderAspectRatio::new(w.aspect_ratio)
}

impl AspectRatio {
    /// An aspect ratio box with no child yet.
    pub fn new(aspect_ratio: f64) -> Self {
        Self {
            aspect_ratio,
            child: None,
        }
    }
}

mirror_widget! {
    /// Sizes its child to a fraction of the available space. Flutter's
    /// `FractionallySizedBox`.
    FractionallySizedBox => RenderFractionallySizedBox, layout_if,
    fields {
        /// Fraction of the max width, or `None` to pass the width through.
        width_factor: Option<f64>,
        /// Fraction of the max height, or `None` to pass the height through.
        height_factor: Option<f64>,
        /// Where the child goes.
        alignment: Alignment,
    },
    create(w) RenderFractionallySizedBox::new(w.width_factor, w.height_factor).with_alignment(w.alignment)
}

impl FractionallySizedBox {
    /// A centered fractional box with no child yet.
    pub fn new(width_factor: Option<f64>, height_factor: Option<f64>) -> Self {
        Self {
            width_factor,
            height_factor,
            alignment: Alignment::CENTER,
            child: None,
        }
    }
}

mirror_widget! {
    /// Scales and positions its child according to a [`BoxFit`]. Flutter's
    /// `FittedBox`.
    FittedBox => RenderFittedBox, layout_if,
    fields {
        /// How the child is inscribed.
        fit: BoxFit,
        /// Where the child goes.
        alignment: Alignment,
        /// How overflow is clipped.
        clip_behavior: Clip,
    },
    create(w) RenderFittedBox::new(w.fit, w.alignment, w.clip_behavior)
}

impl FittedBox {
    /// A `contain`, centered, unclipped fitted box with no child yet.
    pub fn new(fit: BoxFit) -> Self {
        Self {
            fit,
            alignment: Alignment::CENTER,
            clip_behavior: Clip::None,
            child: None,
        }
    }
}

mirror_widget! {
    /// Sizes its child to its intrinsic width. Flutter's `IntrinsicWidth`.
    IntrinsicWidth => RenderIntrinsicWidth, layout_if,
    fields {
        /// Rounds the width up to a multiple of this.
        step_width: Option<f64>,
        /// Rounds the height up to a multiple of this.
        step_height: Option<f64>,
    },
    create(w) RenderIntrinsicWidth::new(w.step_width, w.step_height)
}

impl IntrinsicWidth {
    /// An intrinsic width box with no child yet.
    pub fn new() -> Self {
        Self {
            step_width: None,
            step_height: None,
            child: None,
        }
    }
}

impl Default for IntrinsicWidth {
    fn default() -> Self {
        Self::new()
    }
}

mirror_widget! {
    /// Sizes its child to its intrinsic height. Flutter's `IntrinsicHeight`.
    IntrinsicHeight => RenderIntrinsicHeight, layout_if,
    fields {},
    create(_w) RenderIntrinsicHeight::new()
}

impl IntrinsicHeight {
    /// An intrinsic height box with no child yet.
    pub fn new() -> Self {
        Self { child: None }
    }
}

impl Default for IntrinsicHeight {
    fn default() -> Self {
        Self::new()
    }
}

mirror_widget! {
    /// Lays its child out but hides it from paint and hit testing, taking
    /// no space. Flutter's `Offstage`.
    Offstage => RenderOffstage, layout_if,
    fields {
        /// Whether the child is hidden.
        offstage: bool,
    },
    create(w) RenderOffstage::new(w.offstage)
}

impl Offstage {
    /// An offstage box with no child yet.
    pub fn new(offstage: bool) -> Self {
        Self {
            offstage,
            child: None,
        }
    }
}

mirror_widget! {
    /// Gives its child different constraints than it gets, possibly
    /// overflowing. Flutter's `OverflowBox`.
    OverflowBox => RenderConstrainedOverflowBox, layout_if,
    fields {
        /// Replaces the incoming min width when set.
        min_width: Option<f64>,
        /// Replaces the incoming max width when set.
        max_width: Option<f64>,
        /// Replaces the incoming min height when set.
        min_height: Option<f64>,
        /// Replaces the incoming max height when set.
        max_height: Option<f64>,
        /// Where the child goes.
        alignment: Alignment,
    },
    create(w) RenderConstrainedOverflowBox::new()
        .with_width(w.min_width, w.max_width)
        .with_height(w.min_height, w.max_height)
        .with_alignment(w.alignment)
}

impl OverflowBox {
    /// An overflow box passing the constraints through, with no child yet.
    pub fn new() -> Self {
        Self {
            min_width: None,
            max_width: None,
            min_height: None,
            max_height: None,
            alignment: Alignment::CENTER,
            child: None,
        }
    }
}

impl Default for OverflowBox {
    fn default() -> Self {
        Self::new()
    }
}

mirror_widget! {
    /// Takes a fixed size and passes its own constraints to its child.
    /// Flutter's `SizedOverflowBox`.
    SizedOverflowBox => RenderSizedOverflowBox, layout_if,
    fields {
        /// The size this box takes.
        requested_size: Size,
        /// Where the child goes.
        alignment: Alignment,
    },
    create(w) RenderSizedOverflowBox::new(w.requested_size).with_alignment(w.alignment)
}

impl SizedOverflowBox {
    /// A centered sized overflow box with no child yet.
    pub fn new(requested_size: Size) -> Self {
        Self {
            requested_size,
            alignment: Alignment::CENTER,
            child: None,
        }
    }
}

mirror_widget! {
    /// Translates its child by a fraction of its size when painting.
    /// Flutter's `FractionalTranslation`.
    FractionalTranslation => RenderFractionalTranslation, paint_if,
    fields {
        /// The translation as a fraction of the size.
        translation: Offset,
        /// Whether hit tests are translated too.
        transform_hit_tests: bool,
    },
    create(w) RenderFractionalTranslation { translation: w.translation, transform_hit_tests: w.transform_hit_tests }
}

impl FractionalTranslation {
    /// A translation with no child yet.
    pub fn new(translation: Offset) -> Self {
        Self {
            translation,
            transform_hit_tests: true,
            child: None,
        }
    }
}

mirror_widget! {
    /// Rotates its child by quarter turns, before layout. Flutter's
    /// `RotatedBox`.
    RotatedBox => RenderRotatedBox, layout_if,
    fields {
        /// Number of clockwise quarter turns.
        quarter_turns: i32,
    },
    create(w) RenderRotatedBox::new(w.quarter_turns)
}

impl RotatedBox {
    /// A rotated box with no child yet.
    pub fn new(quarter_turns: i32) -> Self {
        Self {
            quarter_turns,
            child: None,
        }
    }
}

mirror_widget! {
    /// Makes its subtree invisible to hit testing. Flutter's
    /// `IgnorePointer`. A change repaints (the only non-layout update the
    /// render tree offers), though nothing visible changes.
    IgnorePointer => RenderIgnorePointer, paint_if,
    fields {
        /// Whether hit tests are ignored.
        ignoring: bool,
    },
    create(w) RenderIgnorePointer::new(w.ignoring)
}

impl IgnorePointer {
    /// An ignoring box with no child yet.
    pub fn new() -> Self {
        Self {
            ignoring: true,
            child: None,
        }
    }
}

impl Default for IgnorePointer {
    fn default() -> Self {
        Self::new()
    }
}

mirror_widget! {
    /// Absorbs hit tests, so nothing behind it or below it is hit. Flutter's
    /// `AbsorbPointer`.
    AbsorbPointer => RenderAbsorbPointer, paint_if,
    fields {
        /// Whether hit tests are absorbed.
        absorbing: bool,
    },
    create(w) RenderAbsorbPointer::new(w.absorbing)
}

impl AbsorbPointer {
    /// An absorbing box with no child yet.
    pub fn new() -> Self {
        Self {
            absorbing: true,
            child: None,
        }
    }
}

impl Default for AbsorbPointer {
    fn default() -> Self {
        Self::new()
    }
}

/// A stack that shows only the child at `index`. Flutter's `IndexedStack`.
#[derive(Clone, Debug)]
pub struct IndexedStack {
    /// Where non-positioned children go.
    pub alignment: Alignment,
    /// How non-positioned children are sized.
    pub fit: StackFit,
    /// The visible child, or none.
    pub index: Option<usize>,
    /// The children. All are laid out; only one is painted.
    pub children: Vec<Widget>,
}

impl IndexedStack {
    /// An indexed stack showing `index` of `children`.
    pub fn new(index: Option<usize>, children: impl IntoIterator<Item = Widget>) -> Self {
        Self {
            alignment: Alignment::TOP_LEFT,
            fit: StackFit::Loose,
            index,
            children: children.into_iter().collect(),
        }
    }
}

impl RenderObjectWidget for IndexedStack {
    type Render = RenderIndexedStack;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderIndexedStack {
        RenderIndexedStack::new(
            RenderStack::new(self.alignment, self.fit, Clip::HardEdge),
            self.index,
        )
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderIndexedStack>) {
        render.layout_if(
            |r| r.stack.alignment != self.alignment || r.stack.fit != self.fit || r.index != self.index,
            |r| {
                r.stack.alignment = self.alignment;
                r.stack.fit = self.fit;
                r.index = self.index;
            },
        );
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.children)
    }
}

/// Lays children out in runs, wrapping to a new run when one is full.
/// Flutter's `Wrap`.
#[derive(Clone, Debug)]
pub struct Wrap {
    /// The main axis.
    pub direction: Axis,
    /// How children are placed within a run.
    pub alignment: WrapAlignment,
    /// Space between children in a run.
    pub spacing: f64,
    /// How runs are placed along the cross axis.
    pub run_alignment: WrapAlignment,
    /// Space between runs.
    pub run_spacing: f64,
    /// How children are aligned within a run's cross extent.
    pub cross_axis_alignment: WrapCrossAlignment,
    /// Resolves start and end horizontally.
    pub text_direction: TextDirection,
    /// Resolves start and end vertically.
    pub vertical_direction: VerticalDirection,
    /// How overflow is clipped.
    pub clip_behavior: Clip,
    /// The children.
    pub children: Vec<Widget>,
}

impl Wrap {
    /// A horizontal wrap with Flutter's defaults.
    pub fn new(children: impl IntoIterator<Item = Widget>) -> Self {
        let d = RenderWrap::new(Axis::Horizontal);
        Self {
            direction: d.direction,
            alignment: d.alignment,
            spacing: d.spacing,
            run_alignment: d.run_alignment,
            run_spacing: d.run_spacing,
            cross_axis_alignment: d.cross_axis_alignment,
            text_direction: d.text_direction,
            vertical_direction: d.vertical_direction,
            clip_behavior: d.clip_behavior,
            children: children.into_iter().collect(),
        }
    }

    /// Sets the spacing between children and between runs.
    pub fn spacing(mut self, spacing: f64, run_spacing: f64) -> Self {
        self.spacing = spacing;
        self.run_spacing = run_spacing;
        self
    }

    fn render(&self) -> RenderWrap {
        let mut r = RenderWrap::new(self.direction);
        r.alignment = self.alignment;
        r.spacing = self.spacing;
        r.run_alignment = self.run_alignment;
        r.run_spacing = self.run_spacing;
        r.cross_axis_alignment = self.cross_axis_alignment;
        r.text_direction = self.text_direction;
        r.vertical_direction = self.vertical_direction;
        r.clip_behavior = self.clip_behavior;
        r
    }
}

impl RenderObjectWidget for Wrap {
    type Render = RenderWrap;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderWrap {
        self.render()
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderWrap>) {
        render.layout_if(
            |r| {
                r.direction != self.direction
                    || r.alignment != self.alignment
                    || r.spacing != self.spacing
                    || r.run_alignment != self.run_alignment
                    || r.run_spacing != self.run_spacing
                    || r.cross_axis_alignment != self.cross_axis_alignment
                    || r.text_direction != self.text_direction
                    || r.vertical_direction != self.vertical_direction
            },
            |r| {
                r.direction = self.direction;
                r.alignment = self.alignment;
                r.spacing = self.spacing;
                r.run_alignment = self.run_alignment;
                r.run_spacing = self.run_spacing;
                r.cross_axis_alignment = self.cross_axis_alignment;
                r.text_direction = self.text_direction;
                r.vertical_direction = self.vertical_direction;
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

#[cfg(test)]
mod tests {
    use molt_core::{BoxConstraints, Size};

    use super::*;
    use crate::testing::WidgetTester;
    use crate::{Center, SizedBox};

    #[test]
    fn sizing_wrappers_lay_out_like_flutter() {
        let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
        t.pump_widget(Center::new().child(AspectRatio::new(2.0).child(SizedBox::from_options(None, None))))
            .unwrap();
        let sized = t.find_by_type::<SizedBox>()[0];
        assert_eq!(t.size(sized), Some(Size::new(200.0, 100.0)));

        t.pump_widget(
            FractionallySizedBox::new(Some(0.5), Some(0.25)).child(SizedBox::from_options(None, None)),
        )
        .unwrap();
        let sized = t.find_by_type::<SizedBox>()[0];
        assert_eq!(t.size(sized), Some(Size::new(100.0, 25.0)));

        t.pump_widget(
            Center::new()
                .child(SizedOverflowBox::new(Size::new(10.0, 10.0)).child(SizedBox::new(40.0, 40.0))),
        )
        .unwrap();
        let overflow = t.find_by_type::<SizedOverflowBox>()[0];
        assert_eq!(t.size(overflow), Some(Size::new(10.0, 10.0)));

        t.pump_widget(Center::new().child(RotatedBox::new(1).child(SizedBox::new(30.0, 10.0))))
            .unwrap();
        let rotated = t.find_by_type::<RotatedBox>()[0];
        assert_eq!(t.size(rotated), Some(Size::new(10.0, 30.0)));
    }

    #[test]
    fn wrappers_update_in_place() {
        let mut t = WidgetTester::with_constraints(BoxConstraints::loose(Size::new(200.0, 100.0)));
        t.pump_widget(Offstage::new(false).child(SizedBox::new(5.0, 5.0)))
            .unwrap();
        let element = t.find_by_type::<Offstage>()[0];
        let id = t.render_id(element).unwrap();
        t.pump_widget(Offstage::new(true).child(SizedBox::new(5.0, 5.0)))
            .unwrap();
        assert_eq!(t.render_id(element), Some(id));
        assert_eq!(
            t.owner()
                .render_tree()
                .object::<RenderOffstage>(id)
                .map(|r| r.offstage),
            Some(true)
        );
        assert_eq!(t.size(element), Some(Size::ZERO));
    }

    #[test]
    fn multi_child_wrappers() {
        let mut t = WidgetTester::with_size(Size::new(100.0, 100.0));
        t.pump_widget(Wrap::new((0..5).map(|_| SizedBox::new(30.0, 10.0).into_widget())))
            .unwrap();
        let boxes = t.find_by_type::<SizedBox>();
        // Three per run of 100 px.
        assert_eq!(t.rect(boxes[3]).map(|r| (r.left, r.top)), Some((0.0, 10.0)));
        t.pump_widget(IndexedStack::new(
            Some(1),
            [
                SizedBox::new(10.0, 10.0).into_widget(),
                SizedBox::new(20.0, 20.0).into_widget(),
            ],
        ))
        .unwrap();
        assert_eq!(t.find_by_type::<SizedBox>().len(), 2);
        super::super::tests::assert_consistent(&t);
    }
}
