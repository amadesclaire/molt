//! Material text selection toolbars: the floating mobile toolbar
//! (Flutter's `TextSelectionToolbar` with `TextSelectionToolbarTextButton`)
//! and the desktop context menu (Flutter's `DesktopTextSelectionToolbar`
//! with `DesktopTextSelectionToolbarButton`), plus their layout delegates.

use std::rc::Rc;

use molt_core::{
    BorderRadius, BoxConstraints, Clip, Color, CrossAxisAlignment, EdgeInsets, MainAxisSize, Offset, Size,
};
use molt_text::{FontWeight, TextStyle};
use molt_widgets::{
    Align, BuildCx, Column, ConstrainedBox, CustomSingleChildLayout, EventCx, IntoWidget, Padding, Row,
    SingleChildLayoutDelegate, SizedBox, StatelessWidget, Text, Widget,
};

use crate::color_scheme::{Brightness, ColorScheme};
use crate::ink::InkWell;
use crate::material::{Material, MaterialType};
use crate::shape::MaterialShape;
use crate::theme::Theme;

/// Height of the mobile toolbar. Flutter's `_kToolbarHeight`.
pub const TEXT_SELECTION_TOOLBAR_HEIGHT: f64 = 44.0;
/// Space kept between a toolbar and the screen edges. Flutter's
/// `_kToolbarScreenPadding`.
pub const TOOLBAR_SCREEN_PADDING: f64 = 8.0;
/// Distance between the selection's top and the toolbar above it.
/// Flutter's `_kToolbarContentDistance`.
pub const TOOLBAR_CONTENT_DISTANCE: f64 = 8.0;
/// Distance between the selection's bottom and the toolbar below it (room
/// for the handles). Flutter's `_kToolbarContentDistanceBelow`.
pub const TOOLBAR_CONTENT_DISTANCE_BELOW: f64 = 20.0;
/// Width of the desktop context menu. Flutter's `_kToolbarWidth`.
pub const DESKTOP_TOOLBAR_WIDTH: f64 = 222.0;

/// The kind of a context menu button, which gives its label. Flutter's
/// `ContextMenuButtonType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextMenuButtonType {
    /// Cut the selection.
    Cut,
    /// Copy the selection.
    Copy,
    /// Paste the clipboard.
    Paste,
    /// Select all the text.
    SelectAll,
}

impl ContextMenuButtonType {
    /// The English label. Flutter's `MaterialLocalizations` defaults.
    pub fn label(self) -> &'static str {
        match self {
            Self::Cut => "Cut",
            Self::Copy => "Copy",
            Self::Paste => "Paste",
            Self::SelectAll => "Select all",
        }
    }
}

/// One button of a context menu. Flutter's `ContextMenuButtonItem`.
#[derive(Clone)]
pub struct ContextMenuButtonItem {
    /// What the button does, giving the label.
    pub kind: ContextMenuButtonType,
    /// Called on tap.
    pub on_pressed: Rc<dyn Fn(&mut EventCx<'_>)>,
}

impl std::fmt::Debug for ContextMenuButtonItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContextMenuButtonItem")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl ContextMenuButtonItem {
    /// A button of `kind` calling `on_pressed`.
    pub fn new(kind: ContextMenuButtonType, on_pressed: impl Fn(&mut EventCx<'_>) + 'static) -> Self {
        Self {
            kind,
            on_pressed: Rc::new(on_pressed),
        }
    }
}

/// Whether the scheme's surface is one of the baseline themes', where
/// Flutter's toolbars use white (light) or `0xff424242` (dark) instead.
fn is_default_surface(scheme: &ColorScheme) -> bool {
    let base = match scheme.brightness {
        Brightness::Light => ColorScheme::light(),
        Brightness::Dark => ColorScheme::dark(),
    };
    scheme.surface == base.surface
}

/// The toolbar background. Flutter's `_TextSelectionToolbarContainer._getColor`.
pub fn toolbar_color(scheme: &ColorScheme) -> Color {
    if !is_default_surface(scheme) {
        return scheme.surface;
    }
    match scheme.brightness {
        Brightness::Light => Color::from_rgba8(0xff, 0xff, 0xff, 0xff),
        Brightness::Dark => Color::from_argb32(0xff42_4242),
    }
}

/// The toolbar button text color. Flutter's
/// `TextSelectionToolbarTextButton._getForegroundColor`.
pub fn toolbar_foreground_color(scheme: &ColorScheme) -> Color {
    let base = match scheme.brightness {
        Brightness::Light => ColorScheme::light(),
        Brightness::Dark => ColorScheme::dark(),
    };
    if scheme.on_surface != base.on_surface {
        return scheme.on_surface;
    }
    match scheme.brightness {
        Brightness::Light => Color::from_argb32(0xdd00_0000),
        Brightness::Dark => Color::from_argb32(0xffff_ffff),
    }
}

/// Places the mobile toolbar above `anchor_above`, or below
/// `anchor_below` when it does not fit, centered horizontally and kept
/// inside the screen padding. Flutter's `TextSelectionToolbarLayoutDelegate`
/// inside the toolbar's screen padding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSelectionToolbarLayoutDelegate {
    /// Where the toolbar's bottom center goes when it fits above.
    pub anchor_above: Offset,
    /// Where the toolbar's top center goes otherwise.
    pub anchor_below: Offset,
}

impl TextSelectionToolbarLayoutDelegate {
    /// The toolbar's position for a toolbar of `child` size in an area of
    /// `size`.
    pub fn position(&self, size: Size, child: Size) -> Offset {
        let pad = TOOLBAR_SCREEN_PADDING;
        let fits_above = self.anchor_above.dy - pad >= child.height;
        let anchor = if fits_above {
            self.anchor_above
        } else {
            self.anchor_below
        };
        let max_x = (size.width - 2.0 * pad - child.width).max(0.0);
        let x = (anchor.dx - pad - child.width / 2.0).clamp(0.0, max_x) + pad;
        let y = if fits_above {
            anchor.dy - child.height
        } else {
            anchor.dy
        };
        Offset::new(x, y)
    }
}

impl SingleChildLayoutDelegate for TextSelectionToolbarLayoutDelegate {
    fn get_constraints_for_child(&self, constraints: BoxConstraints) -> BoxConstraints {
        constraints.loosen()
    }

    fn get_position_for_child(&self, size: Size, child_size: Size) -> Offset {
        self.position(size, child_size)
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}

/// Places the desktop context menu with its top left at the pointer,
/// flipped left or up when it would leave the screen padding. Flutter's
/// `DesktopTextSelectionToolbarLayoutDelegate`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DesktopTextSelectionToolbarLayoutDelegate {
    /// The pointer position.
    pub anchor: Offset,
}

impl DesktopTextSelectionToolbarLayoutDelegate {
    /// The menu's position for a menu of `child` size in an area of `size`.
    pub fn position(&self, size: Size, child: Size) -> Offset {
        let pad = TOOLBAR_SCREEN_PADDING;
        let x = if self.anchor.dx + child.width > size.width - pad {
            (self.anchor.dx - child.width).max(pad)
        } else {
            self.anchor.dx
        };
        let y = if self.anchor.dy + child.height > size.height - pad {
            (self.anchor.dy - child.height).max(pad)
        } else {
            self.anchor.dy
        };
        Offset::new(x, y)
    }
}

impl SingleChildLayoutDelegate for DesktopTextSelectionToolbarLayoutDelegate {
    fn get_constraints_for_child(&self, constraints: BoxConstraints) -> BoxConstraints {
        constraints.loosen()
    }

    fn get_position_for_child(&self, size: Size, child_size: Size) -> Offset {
        self.position(size, child_size)
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}

/// The anchors of the mobile toolbar for a selection whose endpoints (the
/// bottom of their lines) are `start` and `end`, with lines of
/// `line_height`. Flutter's `TextSelectionToolbarAnchors.fromSelection`
/// for a selection on one line.
pub fn toolbar_anchors(start: Offset, end: Offset, line_height: f64) -> (Offset, Offset) {
    let mid = f64::midpoint(start.dx, end.dx);
    let top = start.dy.min(end.dy) - line_height;
    let bottom = start.dy.max(end.dy);
    (
        Offset::new(mid, top - TOOLBAR_CONTENT_DISTANCE),
        Offset::new(mid, bottom + TOOLBAR_CONTENT_DISTANCE_BELOW),
    )
}

/// The floating mobile toolbar: a pill of text buttons. Flutter's
/// `TextSelectionToolbar` (without the overflow menu).
#[derive(Clone, Debug)]
pub struct TextSelectionToolbar {
    /// Where the toolbar's bottom center goes when it fits above.
    pub anchor_above: Offset,
    /// Where its top center goes otherwise.
    pub anchor_below: Offset,
    /// The buttons.
    pub items: Vec<ContextMenuButtonItem>,
}

impl TextSelectionToolbar {
    /// A toolbar of `items` at the anchors.
    pub fn new(anchor_above: Offset, anchor_below: Offset, items: Vec<ContextMenuButtonItem>) -> Self {
        Self {
            anchor_above,
            anchor_below,
            items,
        }
    }
}

/// The padding of a mobile toolbar button. Flutter's
/// `TextSelectionToolbarTextButton.getPadding`.
fn mobile_button_padding(index: usize, total: usize) -> EdgeInsets {
    const END: f64 = 14.5;
    const MIDDLE: f64 = 9.5;
    let left = if index == 0 { END } else { MIDDLE };
    let right = if index + 1 == total { END } else { MIDDLE };
    EdgeInsets::ltrb(left, 0.0, right, 0.0)
}

fn toolbar_button(
    item: &ContextMenuButtonItem,
    padding: EdgeInsets,
    min: Size,
    style: TextStyle,
    align: molt_core::Alignment,
) -> Widget {
    let on_pressed = Rc::clone(&item.on_pressed);
    let fg = style.color.unwrap_or(Color::BLACK);
    InkWell::new()
        .overlay_color(crate::buttons::state_layer(fg))
        .on_tap(move |cx| on_pressed(cx))
        .child(
            ConstrainedBox::new(BoxConstraints::new(
                min.width,
                f64::INFINITY,
                min.height,
                f64::INFINITY,
            ))
            .child(
                Padding::new(padding).child(
                    Align::new(align)
                        .factors(Some(1.0), Some(1.0))
                        .child(Text::new(item.kind.label()).style(style).max_lines(1)),
                ),
            ),
        )
        .into_widget()
}

impl StatelessWidget for TextSelectionToolbar {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let style = theme
            .text_theme
            .label_large
            .clone()
            .with_color(toolbar_foreground_color(scheme));
        let total = self.items.len();
        let buttons: Vec<Widget> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                toolbar_button(
                    item,
                    mobile_button_padding(i, total),
                    Size::new(48.0, TEXT_SELECTION_TOOLBAR_HEIGHT),
                    style.clone(),
                    molt_core::Alignment::CENTER,
                )
            })
            .collect();
        let bar = Material::of_type(MaterialType::Card)
            .color(toolbar_color(scheme))
            .elevation(1.0)
            .shape(MaterialShape::RoundedRectangle(BorderRadius::circular(
                TEXT_SELECTION_TOOLBAR_HEIGHT / 2.0,
            )))
            .clip_behavior(Clip::AntiAlias)
            .child(
                SizedBox::from_options(None, Some(TEXT_SELECTION_TOOLBAR_HEIGHT))
                    .child(Row::new(buttons).main_axis_size(MainAxisSize::Min)),
            );
        CustomSingleChildLayout::new(TextSelectionToolbarLayoutDelegate {
            anchor_above: self.anchor_above,
            anchor_below: self.anchor_below,
        })
        .child(bar)
        .into_widget()
    }
}

/// The desktop context menu: a column of full width text buttons at the
/// pointer. Flutter's `DesktopTextSelectionToolbar`.
#[derive(Clone, Debug)]
pub struct DesktopTextSelectionToolbar {
    /// The pointer position the menu opens at.
    pub anchor: Offset,
    /// The buttons.
    pub items: Vec<ContextMenuButtonItem>,
}

impl DesktopTextSelectionToolbar {
    /// A menu of `items` at `anchor`.
    pub fn new(anchor: Offset, items: Vec<ContextMenuButtonItem>) -> Self {
        Self { anchor, items }
    }
}

impl StatelessWidget for DesktopTextSelectionToolbar {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        // Flutter's `_kToolbarButtonFontStyle`.
        let style = TextStyle::new()
            .with_font_size(14.0)
            .with_letter_spacing(-0.15)
            .with_font_weight(FontWeight::NORMAL)
            .with_color(toolbar_foreground_color(scheme));
        let buttons: Vec<Widget> = self
            .items
            .iter()
            .map(|item| {
                toolbar_button(
                    item,
                    EdgeInsets::ltrb(20.0, 0.0, 20.0, 3.0),
                    Size::new(DESKTOP_TOOLBAR_WIDTH, 36.0),
                    style.clone(),
                    molt_core::Alignment::CENTER_LEFT,
                )
            })
            .collect();
        let menu = SizedBox::from_options(Some(DESKTOP_TOOLBAR_WIDTH), None).child(
            Material::of_type(MaterialType::Card)
                .color(toolbar_color(scheme))
                .elevation(1.0)
                .shape(MaterialShape::RoundedRectangle(BorderRadius::circular(7.0)))
                .clip_behavior(Clip::AntiAlias)
                .child(
                    Padding::new(EdgeInsets::symmetric(0.0, 8.0)).child(
                        Column::new(buttons)
                            .main_axis_size(MainAxisSize::Min)
                            .cross_axis_alignment(CrossAxisAlignment::Stretch),
                    ),
                ),
        );
        CustomSingleChildLayout::new(DesktopTextSelectionToolbarLayoutDelegate { anchor: self.anchor })
            .child(menu)
            .into_widget()
    }
}
