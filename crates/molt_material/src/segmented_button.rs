//! Flutter's Material 3 `SegmentedButton`: a row of equal width segments
//! in a stadium outline, single or multiple selection, with a check icon
//! on selected segments.

use std::fmt;
use std::rc::Rc;

use molt_core::{CrossAxisAlignment, EdgeInsets, MainAxisAlignment, MainAxisSize};
use molt_paint::BorderSide;
use molt_widgets::{
    BuildCx, ColoredBox, Expanded, IntoWidget, IntrinsicWidth, Padding, Row, SizedBox, StatelessWidget, Text,
    Widget,
};

use crate::icon_theme::{IconTheme, IconThemeData};
use crate::icons::{Icon, Icons};
use crate::ink::InkWell;
use crate::material::Material;
use crate::shape::MaterialShape;
use crate::theme::Theme;

/// The visible height of a segmented button. Flutter's M3 default
/// (`_SegmentedButtonDefaultsM3`, minimum size 40 at standard density).
pub const SEGMENTED_BUTTON_HEIGHT: f64 = 40.0;

/// The size of a segment's icon.
pub const SEGMENT_ICON_SIZE: f64 = 18.0;

/// One segment. Flutter's `ButtonSegment<T>`.
#[derive(Clone)]
pub struct ButtonSegment<T> {
    /// The value the segment stands for.
    pub value: T,
    /// An icon before the label.
    pub icon: Option<Widget>,
    /// The label.
    pub label: Option<String>,
    /// Whether it can be chosen.
    pub enabled: bool,
}

impl<T: fmt::Debug> fmt::Debug for ButtonSegment<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ButtonSegment")
            .field("value", &self.value)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl<T> ButtonSegment<T> {
    /// A segment for `value`.
    pub fn new(value: T) -> Self {
        Self {
            value,
            icon: None,
            label: None,
            enabled: true,
        }
    }

    /// Sets the label.
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Sets the icon.
    #[must_use]
    pub fn icon<M>(mut self, icon: impl IntoWidget<M>) -> Self {
        self.icon = Some(icon.into_widget());
        self
    }

    /// Enables or disables the segment.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Called with the new selection.
pub type SelectionChanged<T> = Rc<dyn Fn(&mut molt_widgets::EventCx<'_>, Vec<T>)>;

/// A Material 3 segmented button. Flutter's `SegmentedButton<T>`.
pub struct SegmentedButton<T: Clone + PartialEq + 'static> {
    /// The segments, in order.
    pub segments: Vec<ButtonSegment<T>>,
    /// The selected values.
    pub selected: Vec<T>,
    /// Called with the new selection; `None` disables the button.
    pub on_selection_changed: Option<SelectionChanged<T>>,
    /// Whether several segments may be selected.
    pub multi_selection_enabled: bool,
    /// Whether the selection may become empty.
    pub empty_selection_allowed: bool,
    /// Whether selected segments show a check icon.
    pub show_selected_icon: bool,
}

impl<T: Clone + PartialEq + 'static> Clone for SegmentedButton<T> {
    fn clone(&self) -> Self {
        Self {
            segments: self.segments.clone(),
            selected: self.selected.clone(),
            on_selection_changed: self.on_selection_changed.clone(),
            multi_selection_enabled: self.multi_selection_enabled,
            empty_selection_allowed: self.empty_selection_allowed,
            show_selected_icon: self.show_selected_icon,
        }
    }
}

impl<T: Clone + PartialEq + fmt::Debug + 'static> fmt::Debug for SegmentedButton<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SegmentedButton")
            .field("segments", &self.segments)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl<T: Clone + PartialEq + 'static> SegmentedButton<T> {
    /// A button over `segments` with `selected` chosen.
    pub fn new(segments: Vec<ButtonSegment<T>>, selected: Vec<T>) -> Self {
        Self {
            segments,
            selected,
            on_selection_changed: None,
            multi_selection_enabled: false,
            empty_selection_allowed: false,
            show_selected_icon: true,
        }
    }

    /// Sets `on_selection_changed`.
    #[must_use]
    pub fn on_selection_changed(
        mut self,
        f: impl Fn(&mut molt_widgets::EventCx<'_>, Vec<T>) + 'static,
    ) -> Self {
        self.on_selection_changed = Some(Rc::new(f));
        self
    }

    /// Allows several selected segments.
    #[must_use]
    pub fn multi_selection_enabled(mut self, enabled: bool) -> Self {
        self.multi_selection_enabled = enabled;
        self
    }

    /// Allows an empty selection.
    #[must_use]
    pub fn empty_selection_allowed(mut self, allowed: bool) -> Self {
        self.empty_selection_allowed = allowed;
        self
    }

    /// Shows or hides the check icon.
    #[must_use]
    pub fn show_selected_icon(mut self, show: bool) -> Self {
        self.show_selected_icon = show;
        self
    }

    /// The selection after a tap on `value`. Flutter's
    /// `_SegmentedButtonState._handleOnPressed`.
    pub fn toggled(&self, value: &T) -> Option<Vec<T>> {
        let selected = self.selected.contains(value);
        if self.multi_selection_enabled {
            let mut next = self.selected.clone();
            if selected {
                if next.len() == 1 && !self.empty_selection_allowed {
                    return None;
                }
                next.retain(|v| v != value);
            } else {
                next.push(value.clone());
            }
            Some(next)
        } else if selected {
            self.empty_selection_allowed.then(Vec::new)
        } else {
            Some(vec![value.clone()])
        }
    }
}

impl<T: Clone + PartialEq + 'static> StatelessWidget for SegmentedButton<T> {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = theme.color_scheme;
        let enabled = self.on_selection_changed.is_some();
        let outline = if enabled {
            scheme.outline
        } else {
            scheme.on_surface.scale_alpha(0.12)
        };
        let mut children = Vec::new();
        for (i, segment) in self.segments.iter().enumerate() {
            if i > 0 {
                children.push(
                    ColoredBox::new(outline)
                        .child(SizedBox::new(1.0, SEGMENTED_BUTTON_HEIGHT))
                        .into_widget(),
                );
            }
            children.push(Expanded::new(self.segment(segment, &theme, enabled)).into_widget());
        }
        let row = Row::new(children).cross_axis_alignment(CrossAxisAlignment::Stretch);
        let button = Material::new()
            .color(molt_core::Color::TRANSPARENT)
            .shape(MaterialShape::Stadium)
            .side(BorderSide::new(outline, 1.0))
            .clip_behavior(molt_core::Clip::AntiAlias)
            .child(SizedBox::from_options(None, Some(SEGMENTED_BUTTON_HEIGHT)).child(row));
        // The padded tap target: 48 high around the 40 visible, taps above
        // and below going to the segment under them.
        crate::input_padding::InputPadding::new(
            molt_core::Size::new(0.0, crate::input_decorator::MIN_INTERACTIVE_DIMENSION),
            IntrinsicWidth::new().child(button),
        )
        .keep_horizontal(true)
        .into_widget()
    }
}

impl<T: Clone + PartialEq + 'static> SegmentedButton<T> {
    fn segment(&self, segment: &ButtonSegment<T>, theme: &crate::theme::ThemeData, enabled: bool) -> Widget {
        let scheme = theme.color_scheme;
        let enabled = enabled && segment.enabled;
        let selected = self.selected.contains(&segment.value);
        let fg = match (enabled, selected) {
            (false, _) => scheme.on_surface.scale_alpha(0.38),
            (true, true) => scheme.on_secondary_container,
            (true, false) => scheme.on_surface,
        };
        let bg = if selected && enabled {
            scheme.secondary_container
        } else if selected {
            scheme.on_surface.scale_alpha(0.12)
        } else {
            molt_core::Color::TRANSPARENT
        };
        let mut content: Vec<Widget> = Vec::new();
        let icon = if selected && self.show_selected_icon {
            Some(Icon::new(Icons::check()).into_widget())
        } else {
            segment.icon.clone()
        };
        let has_icon = icon.is_some();
        if let Some(icon) = icon {
            content.push(
                IconTheme::merge(
                    IconThemeData::new().with_color(fg).with_size(SEGMENT_ICON_SIZE),
                    icon,
                )
                .into_widget(),
            );
        }
        if let Some(label) = &segment.label {
            if has_icon {
                content.push(SizedBox::new(8.0, 0.0).into_widget());
            }
            let style = theme.text_theme.label_large.clone().with_color(fg);
            content.push(Text::new(label.clone()).style(style).max_lines(1).into_widget());
        }
        let row = Row::new(content)
            .main_axis_size(MainAxisSize::Min)
            .main_axis_alignment(MainAxisAlignment::Center)
            .cross_axis_alignment(CrossAxisAlignment::Center);
        let padded = Padding::new(EdgeInsets::symmetric(12.0, 0.0)).child(row);
        let mut ink = InkWell::new()
            .overlay_color(crate::buttons::state_layer(fg))
            .child(molt_widgets::Center::new().child(padded));
        if enabled {
            let next = self.toggled(&segment.value);
            let on_changed = self.on_selection_changed.clone();
            ink = ink.on_tap(move |cx| {
                if let (Some(f), Some(next)) = (&on_changed, &next) {
                    f(cx, next.clone());
                }
            });
        }
        Material::new().color(bg).child(ink).into_widget()
    }
}
