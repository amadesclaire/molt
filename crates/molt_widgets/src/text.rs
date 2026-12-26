//! Text widgets and text direction: [`Directionality`], [`DefaultTextStyle`],
//! [`RichText`] and [`Text`], plus the directional layout widgets that
//! resolve start and end through [`Directionality`].
//!
//! Text lays out with the render tree's
//! [`FontCollection`](molt_text::FontCollection) service. Install one with
//! [`BuildOwner::insert_service`](crate::BuildOwner::insert_service);
//! [`WidgetTester`](crate::testing::WidgetTester) installs the bundled test
//! fonts.

use molt_core::{Alignment, AlignmentDirectional, EdgeInsetsDirectional, TextDirection};
use molt_render::{RenderPadding, RenderPositionedBox};
use molt_text::{
    ParagraphConfig, RenderParagraph, RenderParagraphChange, TextAlign, TextOverflow, TextSpan, TextStyle,
};

use crate::basic::Positioned;
use crate::context::BuildCx;
use crate::widget::{
    Children, InheritedWidget, IntoWidget, RenderMut, RenderObjectWidget, StatelessWidget, Widget,
};

// ---------------------------------------------------------------------------
// Directionality.

/// Makes a text direction available to its subtree. Flutter's
/// `Directionality`.
///
/// Read it with [`Directionality::of`]. Text resolves [`TextAlign::Start`]
/// through it, and [`PaddingDirectional`], [`AlignDirectional`] and
/// [`PositionedDirectional`] resolve start and end through it.
#[derive(Clone, Debug)]
pub struct Directionality {
    /// The direction for the subtree.
    pub text_direction: TextDirection,
    /// The subtree.
    pub child: Widget,
}

impl Directionality {
    /// Gives `child` the direction `text_direction`.
    pub fn new<M>(text_direction: TextDirection, child: impl IntoWidget<M>) -> Self {
        Self {
            text_direction,
            child: child.into_widget(),
        }
    }

    /// The direction of the nearest enclosing `Directionality`, registering
    /// a dependency so the caller rebuilds when it changes. Left to right
    /// when there is none. Flutter asserts that one exists; molt defaults
    /// so that tests and simple apps need no wrapper.
    pub fn of(cx: &mut BuildCx<'_>) -> TextDirection {
        Self::maybe_of(cx).unwrap_or(TextDirection::Ltr)
    }

    /// The direction of the nearest enclosing `Directionality`, with a
    /// dependency, or `None` when there is none.
    pub fn maybe_of(cx: &mut BuildCx<'_>) -> Option<TextDirection> {
        cx.depend_on::<Self>().map(|d| d.text_direction)
    }
}

impl InheritedWidget for Directionality {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.text_direction != old.text_direction
    }
}

// ---------------------------------------------------------------------------
// DefaultTextStyle.

/// The text defaults a [`DefaultTextStyle`] provides, as returned by
/// [`DefaultTextStyle::of`].
#[derive(Clone, Debug, PartialEq)]
pub struct DefaultTextStyleData {
    /// The style text merges its own style onto.
    pub style: TextStyle,
    /// The alignment for text that sets none. `None` means
    /// [`TextAlign::Start`].
    pub text_align: Option<TextAlign>,
    /// Whether lines wrap at soft line breaks.
    pub soft_wrap: bool,
    /// How overflowing text is shown.
    pub overflow: TextOverflow,
    /// The line limit for text that sets none.
    pub max_lines: Option<usize>,
}

impl Default for DefaultTextStyleData {
    /// Flutter's `DefaultTextStyle.fallback()`: an empty style, soft
    /// wrapping, clipped, no line limit.
    fn default() -> Self {
        Self {
            style: TextStyle::new(),
            text_align: None,
            soft_wrap: true,
            overflow: TextOverflow::Clip,
            max_lines: None,
        }
    }
}

/// The text style, alignment and overflow behavior that [`Text`] widgets
/// below it use when they set none. Flutter's `DefaultTextStyle`.
///
/// It replaces the enclosing default; use [`DefaultTextStyle::merge`] to
/// extend it instead.
#[derive(Clone, Debug)]
pub struct DefaultTextStyle {
    /// The defaults.
    pub data: DefaultTextStyleData,
    /// The subtree.
    pub child: Widget,
}

impl DefaultTextStyle {
    /// Makes `style` the default text style of `child`, with Flutter's
    /// defaults for the other settings.
    pub fn new<M>(style: TextStyle, child: impl IntoWidget<M>) -> Self {
        Self {
            data: DefaultTextStyleData {
                style,
                ..DefaultTextStyleData::default()
            },
            child: child.into_widget(),
        }
    }

    /// Sets the alignment.
    pub fn text_align(mut self, text_align: TextAlign) -> Self {
        self.data.text_align = Some(text_align);
        self
    }

    /// Sets soft wrapping.
    pub fn soft_wrap(mut self, soft_wrap: bool) -> Self {
        self.data.soft_wrap = soft_wrap;
        self
    }

    /// Sets the overflow mode.
    pub fn overflow(mut self, overflow: TextOverflow) -> Self {
        self.data.overflow = overflow;
        self
    }

    /// Sets the line limit.
    pub fn max_lines(mut self, max_lines: usize) -> Self {
        self.data.max_lines = Some(max_lines);
        self
    }

    /// A widget that merges the given settings onto the enclosing default
    /// and provides the result to `child`. Flutter's
    /// `DefaultTextStyle.merge`.
    pub fn merge<M>(child: impl IntoWidget<M>) -> MergeDefaultTextStyle {
        MergeDefaultTextStyle {
            style: None,
            text_align: None,
            soft_wrap: None,
            overflow: None,
            max_lines: None,
            child: child.into_widget(),
        }
    }

    /// The defaults of the nearest enclosing `DefaultTextStyle`, registering
    /// a dependency, or [`DefaultTextStyleData::default`] when there is none.
    pub fn of(cx: &mut BuildCx<'_>) -> DefaultTextStyleData {
        cx.depend_on::<Self>().map(|d| d.data.clone()).unwrap_or_default()
    }
}

impl InheritedWidget for DefaultTextStyle {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.data != old.data
    }
}

/// Merges settings onto the enclosing [`DefaultTextStyle`]. Built by
/// [`DefaultTextStyle::merge`]. Unset settings are inherited.
#[derive(Clone, Debug)]
pub struct MergeDefaultTextStyle {
    /// Merged onto the enclosing style with [`TextStyle::merge`].
    pub style: Option<TextStyle>,
    /// Replaces the enclosing alignment when set.
    pub text_align: Option<TextAlign>,
    /// Replaces the enclosing soft wrapping when set.
    pub soft_wrap: Option<bool>,
    /// Replaces the enclosing overflow mode when set.
    pub overflow: Option<TextOverflow>,
    /// Replaces the enclosing line limit when set.
    pub max_lines: Option<usize>,
    /// The subtree.
    pub child: Widget,
}

impl MergeDefaultTextStyle {
    /// Sets the style to merge.
    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Sets the alignment.
    pub fn text_align(mut self, text_align: TextAlign) -> Self {
        self.text_align = Some(text_align);
        self
    }

    /// Sets soft wrapping.
    pub fn soft_wrap(mut self, soft_wrap: bool) -> Self {
        self.soft_wrap = Some(soft_wrap);
        self
    }

    /// Sets the overflow mode.
    pub fn overflow(mut self, overflow: TextOverflow) -> Self {
        self.overflow = Some(overflow);
        self
    }

    /// Sets the line limit.
    pub fn max_lines(mut self, max_lines: usize) -> Self {
        self.max_lines = Some(max_lines);
        self
    }
}

impl StatelessWidget for MergeDefaultTextStyle {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let parent = DefaultTextStyle::of(cx);
        let data = DefaultTextStyleData {
            style: match &self.style {
                Some(style) => parent.style.merge(style),
                None => parent.style,
            },
            text_align: self.text_align.or(parent.text_align),
            soft_wrap: self.soft_wrap.unwrap_or(parent.soft_wrap),
            overflow: self.overflow.unwrap_or(parent.overflow),
            max_lines: self.max_lines.or(parent.max_lines),
        };
        DefaultTextStyle {
            data,
            child: self.child.clone(),
        }
        .into_widget()
    }
}

// ---------------------------------------------------------------------------
// RichText and Text.

/// Shows a [`TextSpan`] with explicit settings. Flutter's `RichText`, over
/// [`RenderParagraph`].
///
/// It does not read [`DefaultTextStyle`]; [`Text`] does that and builds a
/// `RichText`. The text direction, when not set, comes from
/// [`Directionality::of`].
///
/// Updates go through [`RenderParagraph::compare`], so a color-only change
/// repaints without a relayout.
#[derive(Clone, Debug, PartialEq)]
pub struct RichText {
    /// The text and its styles.
    pub text: TextSpan,
    /// The style under the span's own styles.
    pub style: TextStyle,
    /// How lines are placed horizontally.
    pub text_align: TextAlign,
    /// The base direction. `None` reads [`Directionality::of`].
    pub text_direction: Option<TextDirection>,
    /// Whether lines wrap at soft line breaks.
    pub soft_wrap: bool,
    /// How overflowing text is shown.
    pub overflow: TextOverflow,
    /// The most lines to show.
    pub max_lines: Option<usize>,
    /// Multiplier for every font size.
    pub text_scale_factor: f64,
}

impl RichText {
    /// `text` with Flutter's defaults.
    pub fn new(text: TextSpan) -> Self {
        Self {
            text,
            style: TextStyle::new(),
            text_align: TextAlign::Start,
            text_direction: None,
            soft_wrap: true,
            overflow: TextOverflow::Clip,
            max_lines: None,
            text_scale_factor: 1.0,
        }
    }

    fn config(&self, cx: &mut BuildCx<'_>) -> ParagraphConfig {
        let text_direction = match self.text_direction {
            Some(direction) => direction,
            None => Directionality::of(cx),
        };
        ParagraphConfig {
            text: self.text.clone(),
            base_style: self.style.clone(),
            text_align: self.text_align,
            text_direction,
            soft_wrap: self.soft_wrap,
            overflow: self.overflow,
            max_lines: self.max_lines,
            text_scale_factor: self.text_scale_factor,
        }
    }
}

impl RenderObjectWidget for RichText {
    type Render = RenderParagraph;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderParagraph {
        RenderParagraph::new(self.config(cx))
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderParagraph>) {
        let config = self.config(cx);
        match render.get().map(|p| p.compare(&config)) {
            Some(RenderParagraphChange::Layout) => {
                render.layout(|p| {
                    p.update_from(config);
                });
            }
            Some(RenderParagraphChange::Paint) => {
                let mut actual = RenderParagraphChange::Paint;
                render.paint(|p| actual = p.update_from(config));
                if actual == RenderParagraphChange::Layout {
                    // The paragraph could not be restyled in place and was
                    // rebuilt: it needs layout after all.
                    render.layout(|_| {});
                }
            }
            Some(RenderParagraphChange::None) | None => {}
        }
    }
}

/// What a [`Text`] shows.
#[derive(Clone, Debug, PartialEq)]
pub enum TextContent {
    /// A plain string.
    Plain(String),
    /// A styled span tree.
    Rich(Box<TextSpan>),
}

/// A run of text in one style, merged onto the enclosing
/// [`DefaultTextStyle`]. Flutter's `Text`.
///
/// Builds a [`RichText`], inside a [`Semantics`](crate::Semantics) that
/// labels it with the plain text, whose base style is the default style merged with
/// [`style`](Self::style). Unset settings come from the `DefaultTextStyle`
/// (alignment, soft wrap, overflow, line limit) and from
/// [`Directionality`] (direction).
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    /// The text.
    pub content: TextContent,
    /// Merged onto the default style.
    pub style: Option<TextStyle>,
    /// How lines are placed horizontally.
    pub text_align: Option<TextAlign>,
    /// The base direction.
    pub text_direction: Option<TextDirection>,
    /// Whether lines wrap at soft line breaks.
    pub soft_wrap: Option<bool>,
    /// How overflowing text is shown.
    pub overflow: Option<TextOverflow>,
    /// The most lines to show.
    pub max_lines: Option<usize>,
    /// Multiplier for every font size. `None` reads the nearest
    /// [`MediaQuery`](crate::MediaQuery)'s text scale factor, or 1 without
    /// one, as Flutter does.
    pub text_scale: Option<f64>,
}

impl Text {
    /// Shows `data` in the default style.
    pub fn new(data: impl Into<String>) -> Self {
        Self::from_content(TextContent::Plain(data.into()))
    }

    /// Shows a styled span tree. Flutter's `Text.rich`.
    pub fn rich(span: TextSpan) -> Self {
        Self::from_content(TextContent::Rich(Box::new(span)))
    }

    fn from_content(content: TextContent) -> Self {
        Self {
            content,
            style: None,
            text_align: None,
            text_direction: None,
            soft_wrap: None,
            overflow: None,
            max_lines: None,
            text_scale: None,
        }
    }

    /// Sets the style merged onto the default style.
    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Sets the alignment.
    pub fn align(mut self, text_align: TextAlign) -> Self {
        self.text_align = Some(text_align);
        self
    }

    /// Sets the direction.
    pub fn direction(mut self, text_direction: TextDirection) -> Self {
        self.text_direction = Some(text_direction);
        self
    }

    /// Sets soft wrapping.
    pub fn soft_wrap(mut self, soft_wrap: bool) -> Self {
        self.soft_wrap = Some(soft_wrap);
        self
    }

    /// Sets the overflow mode.
    pub fn overflow(mut self, overflow: TextOverflow) -> Self {
        self.overflow = Some(overflow);
        self
    }

    /// Sets the line limit.
    pub fn max_lines(mut self, max_lines: usize) -> Self {
        self.max_lines = Some(max_lines);
        self
    }

    /// Sets the text scale factor.
    pub fn text_scale(mut self, factor: f64) -> Self {
        self.text_scale = Some(factor);
        self
    }

    /// The plain text shown.
    pub fn data(&self) -> String {
        match &self.content {
            TextContent::Plain(s) => s.clone(),
            TextContent::Rich(span) => span.to_plain_text(),
        }
    }
}

impl StatelessWidget for Text {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let defaults = DefaultTextStyle::of(cx);
        let style = match &self.style {
            Some(style) => defaults.style.merge(style),
            None => defaults.style,
        };
        let text = match &self.content {
            TextContent::Plain(s) => TextSpan::text(s.clone()),
            TextContent::Rich(span) => (**span).clone(),
        };
        let text_scale_factor = match self.text_scale {
            Some(scale) => scale,
            None => crate::media_query::MediaQuery::text_scale_factor_of(cx),
        };
        let paragraph = RichText {
            text,
            style,
            text_align: self
                .text_align
                .or(defaults.text_align)
                .unwrap_or(TextAlign::Start),
            text_direction: self.text_direction,
            soft_wrap: self.soft_wrap.unwrap_or(defaults.soft_wrap),
            overflow: self.overflow.unwrap_or(defaults.overflow),
            max_lines: self.max_lines.or(defaults.max_lines),
            text_scale_factor,
        };
        // RenderParagraph describes no semantics, so the label comes from an
        // annotation around it.
        crate::semantics::Semantics::label(self.data(), paragraph).into_widget()
    }
}

// ---------------------------------------------------------------------------
// Directional layout widgets.

/// Insets its child by start/end padding resolved through
/// [`Directionality`]. Flutter's `Padding` with `EdgeInsetsDirectional`
/// (a separate widget here because [`Padding`](crate::Padding) takes plain
/// `EdgeInsets`).
#[derive(Clone, Debug, Default)]
pub struct PaddingDirectional {
    /// Space around the child.
    pub padding: EdgeInsetsDirectional,
    /// The child.
    pub child: Option<Widget>,
}

impl PaddingDirectional {
    /// Directional padding with no child yet.
    pub fn new(padding: EdgeInsetsDirectional) -> Self {
        Self { padding, child: None }
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

impl RenderObjectWidget for PaddingDirectional {
    type Render = RenderPadding;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderPadding {
        RenderPadding::new(self.padding.resolve(Directionality::of(cx)))
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderPadding>) {
        let padding = self.padding.resolve(Directionality::of(cx));
        render.layout_if(|r| r.padding != padding, |r| r.padding = padding);
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Positions its child by an [`AlignmentDirectional`] resolved through
/// [`Directionality`]. Flutter's `Align` with an `AlignmentDirectional`.
#[derive(Clone, Debug)]
pub struct AlignDirectional {
    /// Where the child goes.
    pub alignment: AlignmentDirectional,
    /// Own width as a multiple of the child's, or `None` to expand.
    pub width_factor: Option<f64>,
    /// Own height as a multiple of the child's, or `None` to expand.
    pub height_factor: Option<f64>,
    /// The child.
    pub child: Option<Widget>,
}

impl AlignDirectional {
    /// A directional align with no child yet.
    pub fn new(alignment: AlignmentDirectional) -> Self {
        Self {
            alignment,
            width_factor: None,
            height_factor: None,
            child: None,
        }
    }

    /// Sets the child.
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    fn resolved(&self, cx: &mut BuildCx<'_>) -> Alignment {
        self.alignment.resolve(Directionality::of(cx))
    }
}

impl RenderObjectWidget for AlignDirectional {
    type Render = RenderPositionedBox;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderPositionedBox {
        RenderPositionedBox::new(self.resolved(cx)).with_factors(self.width_factor, self.height_factor)
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderPositionedBox>) {
        let alignment = self.resolved(cx);
        render.layout_if(
            |r| {
                r.alignment != alignment
                    || r.width_factor != self.width_factor
                    || r.height_factor != self.height_factor
            },
            |r| {
                r.alignment = alignment;
                r.width_factor = self.width_factor;
                r.height_factor = self.height_factor;
            },
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

/// Positions a child of a [`Stack`](crate::Stack) by start and end edges
/// resolved through [`Directionality`]. Flutter's `PositionedDirectional`.
/// Builds a [`Positioned`].
#[derive(Clone, Debug)]
pub struct PositionedDirectional {
    /// Distance from the start edge.
    pub start: Option<f64>,
    /// Distance from the top edge.
    pub top: Option<f64>,
    /// Distance from the end edge.
    pub end: Option<f64>,
    /// Distance from the bottom edge.
    pub bottom: Option<f64>,
    /// The width.
    pub width: Option<f64>,
    /// The height.
    pub height: Option<f64>,
    /// The child.
    pub child: Widget,
}

impl PositionedDirectional {
    /// A positioned child with nothing set yet.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            start: None,
            top: None,
            end: None,
            bottom: None,
            width: None,
            height: None,
            child: child.into_widget(),
        }
    }

    /// Sets the start edge.
    pub fn start(mut self, value: f64) -> Self {
        self.start = Some(value);
        self
    }

    /// Sets the top edge.
    pub fn top(mut self, value: f64) -> Self {
        self.top = Some(value);
        self
    }

    /// Sets the end edge.
    pub fn end(mut self, value: f64) -> Self {
        self.end = Some(value);
        self
    }

    /// Sets the bottom edge.
    pub fn bottom(mut self, value: f64) -> Self {
        self.bottom = Some(value);
        self
    }

    /// Sets the width.
    pub fn width(mut self, value: f64) -> Self {
        self.width = Some(value);
        self
    }

    /// Sets the height.
    pub fn height(mut self, value: f64) -> Self {
        self.height = Some(value);
        self
    }
}

impl StatelessWidget for PositionedDirectional {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let (left, right) = match Directionality::of(cx) {
            TextDirection::Ltr => (self.start, self.end),
            TextDirection::Rtl => (self.end, self.start),
        };
        let mut positioned = Positioned::new(self.child.clone());
        positioned.data.left = left;
        positioned.data.top = self.top;
        positioned.data.right = right;
        positioned.data.bottom = self.bottom;
        positioned.data.width = self.width;
        positioned.data.height = self.height;
        positioned.into_widget()
    }
}
