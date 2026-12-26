//! Flutter's `CheckboxListTile`, `SwitchListTile` and `RadioListTile`: a
//! [`ListTile`] whose whole area toggles its control.

use std::fmt;
use std::rc::Rc;

use molt_widgets::{BuildCx, EventCx, IntoWidget, StatelessWidget, ValueCallback, Widget};

use crate::checkbox::Checkbox;
use crate::list_tile::ListTile;
use crate::radio::Radio;
use crate::switch::Switch;

/// Which side of the tile the control sits on. Flutter's
/// `ListTileControlAffinity`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListTileControlAffinity {
    /// Before the title.
    Leading,
    /// After the title.
    Trailing,
    /// The platform's side: trailing, as Flutter on every platform but the
    /// radio tile.
    #[default]
    Platform,
}

/// The text and layout of a tile with a control.
#[derive(Clone, Default)]
struct TileParts {
    title: Option<Widget>,
    subtitle: Option<Widget>,
    secondary: Option<Widget>,
    is_three_line: bool,
    dense: Option<bool>,
    selected: bool,
    affinity: ListTileControlAffinity,
}

impl TileParts {
    /// The tile with `control` placed by the affinity (`leading_default`
    /// for [`ListTileControlAffinity::Platform`]) and `secondary` on the
    /// other side.
    fn tile(
        &self,
        control: Widget,
        leading_default: bool,
        enabled: bool,
        on_tap: Option<molt_widgets::Callback>,
    ) -> ListTile {
        let leading = match self.affinity {
            ListTileControlAffinity::Leading => true,
            ListTileControlAffinity::Trailing => false,
            ListTileControlAffinity::Platform => leading_default,
        };
        let (lead, trail) = if leading {
            (Some(control), self.secondary.clone())
        } else {
            (self.secondary.clone(), Some(control))
        };
        let mut tile = ListTile::new()
            .enabled(enabled)
            .selected(self.selected)
            .three_line(self.is_three_line);
        tile.leading = lead;
        tile.trailing = trail;
        tile.title.clone_from(&self.title);
        tile.subtitle.clone_from(&self.subtitle);
        tile.dense = self.dense;
        tile.on_tap = on_tap.filter(|_| enabled);
        tile
    }
}

macro_rules! part_setters {
    () => {
        /// Sets the title.
        #[must_use]
        pub fn title<M>(mut self, title: impl IntoWidget<M>) -> Self {
            self.parts.title = Some(title.into_widget());
            self
        }

        /// Sets the subtitle.
        #[must_use]
        pub fn subtitle<M>(mut self, subtitle: impl IntoWidget<M>) -> Self {
            self.parts.subtitle = Some(subtitle.into_widget());
            self
        }

        /// Sets the widget on the side away from the control.
        #[must_use]
        pub fn secondary<M>(mut self, secondary: impl IntoWidget<M>) -> Self {
            self.parts.secondary = Some(secondary.into_widget());
            self
        }

        /// Sets the control's side.
        #[must_use]
        pub fn control_affinity(mut self, affinity: ListTileControlAffinity) -> Self {
            self.parts.affinity = affinity;
            self
        }

        /// Makes the tile dense.
        #[must_use]
        pub fn dense(mut self, dense: bool) -> Self {
            self.parts.dense = Some(dense);
            self
        }

        /// Shows the tile selected.
        #[must_use]
        pub fn selected(mut self, selected: bool) -> Self {
            self.parts.selected = selected;
            self
        }

        /// Gives the tile three lines.
        #[must_use]
        pub fn three_line(mut self, three_line: bool) -> Self {
            self.parts.is_three_line = three_line;
            self
        }
    };
}

/// A list tile with a checkbox; tapping anywhere toggles it. Flutter's
/// `CheckboxListTile`.
#[derive(Clone)]
pub struct CheckboxListTile {
    /// Whether checked (`None` for the third state of a tristate box).
    pub value: Option<bool>,
    /// Whether the box cycles through the third state.
    pub tristate: bool,
    /// Called with the new value; `None` disables the tile.
    pub on_changed: Option<ValueCallback<Option<bool>>>,
    parts: TileParts,
}

impl fmt::Debug for CheckboxListTile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CheckboxListTile")
            .field("value", &self.value)
            .finish_non_exhaustive()
    }
}

impl CheckboxListTile {
    /// A tile showing `value`.
    pub fn new(value: bool) -> Self {
        Self {
            value: Some(value),
            tristate: false,
            on_changed: None,
            parts: TileParts::default(),
        }
    }

    /// A tristate tile.
    pub fn tristate(value: Option<bool>) -> Self {
        Self {
            value,
            tristate: true,
            on_changed: None,
            parts: TileParts::default(),
        }
    }

    /// Sets `on_changed`.
    #[must_use]
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, Option<bool>) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    part_setters!();

    /// The value a tap gives. Flutter cycles false, true, null for a
    /// tristate box.
    pub fn next_value(&self) -> Option<bool> {
        match self.value {
            Some(false) => Some(true),
            Some(true) if self.tristate => None,
            Some(true) | None => Some(false),
        }
    }
}

impl StatelessWidget for CheckboxListTile {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let mut checkbox = if self.tristate {
            Checkbox::tristate(self.value)
        } else {
            Checkbox::new(self.value.unwrap_or(false))
        };
        let enabled = self.on_changed.is_some();
        if let Some(f) = self.on_changed.clone() {
            checkbox = checkbox.on_changed(move |cx, v| f(cx, v));
        }
        let next = self.next_value();
        let on_tap = self
            .on_changed
            .clone()
            .map(|f| -> Rc<dyn Fn(&mut EventCx<'_>)> { Rc::new(move |cx| f(cx, next)) });
        self.parts
            .tile(checkbox.into_widget(), false, enabled, on_tap)
            .into_widget()
    }
}

/// A list tile with a switch; tapping anywhere toggles it. Flutter's
/// `SwitchListTile`.
#[derive(Clone)]
pub struct SwitchListTile {
    /// Whether on.
    pub value: bool,
    /// Called with the new value; `None` disables the tile.
    pub on_changed: Option<ValueCallback<bool>>,
    parts: TileParts,
}

impl fmt::Debug for SwitchListTile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SwitchListTile")
            .field("value", &self.value)
            .finish_non_exhaustive()
    }
}

impl SwitchListTile {
    /// A tile showing `value`.
    pub fn new(value: bool) -> Self {
        Self {
            value,
            on_changed: None,
            parts: TileParts::default(),
        }
    }

    /// Sets `on_changed`.
    #[must_use]
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, bool) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    part_setters!();
}

impl StatelessWidget for SwitchListTile {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let mut switch = Switch::new(self.value);
        let enabled = self.on_changed.is_some();
        if let Some(f) = self.on_changed.clone() {
            switch = switch.on_changed(move |cx, v| f(cx, v));
        }
        let next = !self.value;
        let on_tap = self
            .on_changed
            .clone()
            .map(|f| -> Rc<dyn Fn(&mut EventCx<'_>)> { Rc::new(move |cx| f(cx, next)) });
        self.parts
            .tile(switch.into_widget(), false, enabled, on_tap)
            .into_widget()
    }
}

/// A list tile with a radio button; tapping anywhere selects it. Flutter's
/// `RadioListTile`.
pub struct RadioListTile<T: Clone + PartialEq + 'static> {
    /// This tile's value.
    pub value: T,
    /// The group's selected value.
    pub group_value: Option<T>,
    /// Called with this tile's value (or `None` when a toggleable tile is
    /// deselected); `None` disables the tile.
    pub on_changed: Option<ValueCallback<Option<T>>>,
    /// Whether tapping the selected tile deselects it.
    pub toggleable: bool,
    parts: TileParts,
}

impl<T: Clone + PartialEq + 'static> Clone for RadioListTile<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            group_value: self.group_value.clone(),
            on_changed: self.on_changed.clone(),
            toggleable: self.toggleable,
            parts: self.parts.clone(),
        }
    }
}

impl<T: Clone + PartialEq + fmt::Debug + 'static> fmt::Debug for RadioListTile<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RadioListTile")
            .field("value", &self.value)
            .field("group_value", &self.group_value)
            .finish_non_exhaustive()
    }
}

impl<T: Clone + PartialEq + 'static> RadioListTile<T> {
    /// A tile for `value` in a group showing `group_value`.
    pub fn new(value: T, group_value: Option<T>) -> Self {
        Self {
            value,
            group_value,
            on_changed: None,
            toggleable: false,
            parts: TileParts::default(),
        }
    }

    /// Sets `on_changed`.
    #[must_use]
    pub fn on_changed(mut self, f: impl Fn(&mut EventCx<'_>, Option<T>) + 'static) -> Self {
        self.on_changed = Some(Rc::new(f));
        self
    }

    /// Lets a tap on the selected tile deselect it.
    #[must_use]
    pub fn toggleable(mut self, toggleable: bool) -> Self {
        self.toggleable = toggleable;
        self
    }

    part_setters!();
}

impl<T: Clone + PartialEq + 'static> StatelessWidget for RadioListTile<T> {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        let mut radio = Radio::new(self.value.clone(), self.group_value.clone()).toggleable(self.toggleable);
        let enabled = self.on_changed.is_some();
        if let Some(f) = self.on_changed.clone() {
            radio = radio.on_changed(move |cx, v| f(cx, v));
        }
        let selected = self.group_value.as_ref() == Some(&self.value);
        let next = if selected && self.toggleable {
            None
        } else {
            Some(self.value.clone())
        };
        let skip = selected && !self.toggleable;
        let on_tap = self.on_changed.clone().map(|f| -> Rc<dyn Fn(&mut EventCx<'_>)> {
            Rc::new(move |cx| {
                if !skip {
                    f(cx, next.clone());
                }
            })
        });
        // Flutter puts the radio first on every platform.
        self.parts
            .tile(radio.into_widget(), true, enabled, on_tap)
            .into_widget()
    }
}
