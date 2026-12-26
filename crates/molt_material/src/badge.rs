//! Flutter's `Badge`, with Material 3 defaults.

use molt_core::{BorderRadius, BoxConstraints, Color, EdgeInsets, Offset, Size, TextDirection};
use molt_paint::BoxDecoration;
use molt_render::{BaselineCtx, HitTestCtx, IntrinsicCtx, LayoutCtx, PaintCtx, RenderObject, TextBaseline};
use molt_widgets::{
    Align, BuildCx, Children, ConstrainedBox, DecoratedBox, DefaultTextStyle, Directionality, IntoWidget,
    Padding, RenderMut, RenderObjectWidget, SizedBox, StatelessWidget, Widget,
};

use crate::theme::Theme;

/// Diameter of a badge without a label.
pub const BADGE_SMALL_SIZE: f64 = 6.0;
/// Height (and minimum width) of a badge with a label.
pub const BADGE_LARGE_SIZE: f64 = 16.0;

/// A small status marker over the top end corner of its child: a dot, or
/// a pill with a short label such as a count. Flutter's `Badge`.
///
/// The dot's box is inside the child's top end corner. A labelled badge
/// starts 12 before the child's end edge (so a 16 wide badge spills 4
/// past it) and 4 above its top. The badge paints over the child but does
/// not take hits.
#[derive(Clone, Debug)]
pub struct Badge {
    /// The label; a dot when unset.
    pub label: Option<Widget>,
    /// Whether the badge shows.
    pub is_label_visible: bool,
    /// Background; the theme's error color when unset.
    pub background_color: Option<Color>,
    /// Label color; the theme's on-error color when unset.
    pub text_color: Option<Color>,
    /// What the badge marks.
    pub child: Option<Widget>,
}

impl Badge {
    /// A dot badge on `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            label: None,
            is_label_visible: true,
            background_color: None,
            text_color: None,
            child: Some(child.into_widget()),
        }
    }

    /// A badge with no child, for use on its own.
    pub fn standalone() -> Self {
        Self {
            label: None,
            is_label_visible: true,
            background_color: None,
            text_color: None,
            child: None,
        }
    }

    /// A badge with the count `count` on `child`; shows "999+" past 999.
    pub fn count<M>(count: u32, child: impl IntoWidget<M>) -> Self {
        let text = if count > 999 {
            "999+".to_owned()
        } else {
            count.to_string()
        };
        Self::new(child).label(molt_widgets::Text::new(text))
    }

    /// Sets the label.
    pub fn label<M>(mut self, label: impl IntoWidget<M>) -> Self {
        self.label = Some(label.into_widget());
        self
    }

    /// Shows or hides the badge.
    pub fn visible(mut self, visible: bool) -> Self {
        self.is_label_visible = visible;
        self
    }

    /// Sets the background.
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }
}

impl StatelessWidget for Badge {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let bt = &theme.badge_theme;
        let background = self
            .background_color
            .or(bt.background_color)
            .unwrap_or(scheme.error);
        let text_color = self.text_color.or(bt.text_color).unwrap_or(scheme.on_error);
        let rtl = Directionality::maybe_of(cx) == Some(TextDirection::Rtl);
        let badge = match &self.label {
            None => {
                let size = bt.small_size.unwrap_or(BADGE_SMALL_SIZE);
                SizedBox::new(size, size)
                    .child(DecoratedBox::new(BoxDecoration {
                        color: Some(background),
                        border_radius: Some(BorderRadius::circular(size / 2.0)),
                        ..Default::default()
                    }))
                    .into_widget()
            }
            Some(label) => {
                let size = bt.large_size.unwrap_or(BADGE_LARGE_SIZE);
                let style = bt
                    .text_style
                    .clone()
                    .unwrap_or_else(|| theme.text_theme.label_small.clone())
                    .with_color(text_color);
                ConstrainedBox::new(BoxConstraints::new(size, f64::INFINITY, size, size))
                    .child(
                        DecoratedBox::new(BoxDecoration {
                            color: Some(background),
                            border_radius: Some(BorderRadius::circular(size / 2.0)),
                            ..Default::default()
                        })
                        .child(
                            Padding::new(bt.padding.unwrap_or(EdgeInsets::symmetric(4.0, 0.0))).child(
                                Align::new(molt_core::Alignment::CENTER)
                                    .factors(Some(1.0), None)
                                    .child(DefaultTextStyle::new(style, label.clone()).max_lines(1)),
                            ),
                        ),
                    )
                    .into_widget()
            }
        };
        let Some(child) = &self.child else {
            return if self.is_label_visible {
                badge
            } else {
                SizedBox::shrink().into_widget()
            };
        };
        if !self.is_label_visible {
            return child.clone();
        }
        let (from_end, top) = if self.label.is_some() {
            (12.0, -4.0)
        } else {
            (bt.small_size.unwrap_or(BADGE_SMALL_SIZE), 0.0)
        };
        BadgeLayout {
            from_end,
            top,
            rtl,
            children: vec![child.clone(), badge],
        }
        .into_widget()
    }
}

/// Sizes itself to its first child and places the second (the badge) with
/// its start edge `from_end` before the first child's end edge and its top
/// at `top`. Flutter's `_RenderBadge`, with the offset measured from the
/// end edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderBadgeLayout {
    /// Distance from the child's end edge back to the badge's start edge.
    pub from_end: f64,
    /// The badge's top, relative to the child's top.
    pub top: f64,
    /// Whether the end edge is the left edge.
    pub rtl: bool,
}

impl RenderObject for RenderBadgeLayout {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let children = ctx.children();
        let Some(&child) = children.first() else {
            return constraints.constrain(Size::ZERO);
        };
        let size = ctx.layout_child(child, constraints);
        ctx.position_child(child, Offset::ZERO);
        if let Some(&badge) = children.get(1) {
            let b = ctx.layout_child(badge, BoxConstraints::new(0.0, f64::INFINITY, 0.0, f64::INFINITY));
            let x = if self.rtl {
                self.from_end - b.width
            } else {
                size.width - self.from_end
            };
            ctx.position_child(badge, Offset::new(x, self.top));
        }
        size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        ctx.paint_children(offset);
    }

    fn hit_test(&self, ctx: &mut HitTestCtx<'_>, position: Offset) -> bool {
        // Only the child takes hits, like Flutter's badge.
        let Some(child) = ctx.children().next() else {
            return false;
        };
        ctx.hit_test_child(child, position - ctx.child_offset(child))
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        ctx.children()
            .next()
            .map_or(0.0, |c| ctx.child_min_intrinsic_width(c, height))
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        ctx.children()
            .next()
            .map_or(0.0, |c| ctx.child_max_intrinsic_width(c, height))
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        ctx.children()
            .next()
            .map_or(0.0, |c| ctx.child_min_intrinsic_height(c, width))
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        ctx.children()
            .next()
            .map_or(0.0, |c| ctx.child_max_intrinsic_height(c, width))
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        ctx.children()
            .next()
            .map_or(constraints.constrain(Size::ZERO), |c| {
                ctx.child_dry_layout(c, constraints)
            })
    }

    fn compute_distance_to_actual_baseline(
        &self,
        ctx: &BaselineCtx<'_>,
        baseline: TextBaseline,
    ) -> Option<f64> {
        let child = ctx.children().next()?;
        ctx.child_baseline(child, baseline)
    }

    fn debug_name(&self) -> &'static str {
        "RenderBadgeLayout"
    }
}

/// The widget for [`RenderBadgeLayout`]: the child, then the badge.
#[derive(Clone, Debug)]
struct BadgeLayout {
    from_end: f64,
    top: f64,
    rtl: bool,
    children: Vec<Widget>,
}

impl RenderObjectWidget for BadgeLayout {
    type Render = RenderBadgeLayout;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderBadgeLayout {
        RenderBadgeLayout {
            from_end: self.from_end,
            top: self.top,
            rtl: self.rtl,
        }
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderBadgeLayout>) {
        let new = self.create_render_object_value();
        render.layout_if(|r| *r != new, |r| *r = new);
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.children)
    }
}

impl BadgeLayout {
    fn create_render_object_value(&self) -> RenderBadgeLayout {
        RenderBadgeLayout {
            from_end: self.from_end,
            top: self.top,
            rtl: self.rtl,
        }
    }
}
