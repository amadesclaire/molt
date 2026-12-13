//! What one source object says about itself: [`SemanticsConfiguration`], and
//! the widget-style bundle [`SemanticsProperties`] that produces one.

use molt_core::TextDirection;

use crate::flags::{SemanticsAction, SemanticsActions, SemanticsFlag, SemanticsFlags};
use crate::types::{CustomSemanticsAction, OrdinalSortKey, SemanticsRole, SemanticsTag, TextSelection};

/// Unicode right-to-left embedding, put before a right-to-left string joined
/// into a label of another direction.
pub const RLE: char = '\u{202B}';
/// Unicode left-to-right embedding.
pub const LRE: char = '\u{202A}';
/// Unicode pop directional formatting, closes [`RLE`] or [`LRE`].
pub const PDF: char = '\u{202C}';

/// The semantics a single source object (a render object) contributes.
///
/// Mirrors Flutter's `SemanticsConfiguration`. The render layer fills one in
/// per render object (Flutter's `describeSemanticsConfiguration`) and hands
/// it to [`SemanticsTreeBuilder`](crate::SemanticsTreeBuilder). Fields are
/// public; the default is "says nothing".
///
/// The first group of fields controls how the tree is shaped and is never
/// merged. The rest is content, merged by [`absorb`](Self::absorb).
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct SemanticsConfiguration {
    /// This object gets its own node instead of merging into an ancestor's.
    /// Flutter's `Semantics(container: true)`.
    pub is_semantic_boundary: bool,
    /// Every descendant that has semantics gets its own node; none merge
    /// into this one. Flutter's `Semantics(explicitChildNodes: true)`.
    pub explicit_child_nodes: bool,
    /// The node presents all descendants as one node (Flutter's
    /// `MergeSemantics`). Descendant nodes still exist in the tree, marked as
    /// merged into this one, but only this node is sent to the platform.
    /// Needs `is_semantic_boundary` to have its own node, as in Flutter.
    pub is_merging_semantics_of_descendants: bool,
    /// Drops the semantics of everything painted before this object, up to
    /// the nearest boundary ancestor. Flutter's `BlockSemantics`, used by
    /// modal barriers.
    pub is_blocking_semantics_of_previously_painted_nodes: bool,
    /// Actions of this object and its descendants are not offered, except
    /// for accessibility focus changes. Flutter's `IgnorePointer` and
    /// `AbsorbPointer` set this.
    pub is_blocking_user_actions: bool,
    /// Tags added to every node produced below this object.
    pub tags_for_children: Vec<SemanticsTag>,

    /// Boolean properties.
    pub flags: SemanticsFlags,
    /// Supported actions.
    pub actions: SemanticsActions,
    /// Custom actions. Set [`SemanticsAction::CustomAction`] in `actions` too,
    /// or use [`add_custom_action`](Self::add_custom_action), which does both.
    pub custom_actions: Vec<CustomSemanticsAction>,
    /// The label, such as a button's text.
    pub label: String,
    /// The current value, such as a slider's or text field's.
    pub value: String,
    /// The value after [`SemanticsAction::Increase`].
    pub increased_value: String,
    /// The value after [`SemanticsAction::Decrease`].
    pub decreased_value: String,
    /// What happens when the node is activated.
    pub hint: String,
    /// A tooltip.
    pub tooltip: String,
    /// An identifier for tests and automation. Not read out.
    pub identifier: String,
    /// The direction of the strings above. Also picks the traversal order of
    /// this node's children.
    pub text_direction: Option<TextDirection>,
    /// The selection of a text field.
    pub text_selection: Option<TextSelection>,
    /// Current scroll offset.
    pub scroll_position: Option<f64>,
    /// Largest scroll offset.
    pub scroll_extent_max: Option<f64>,
    /// Smallest scroll offset.
    pub scroll_extent_min: Option<f64>,
    /// Number of children a scrollable has, including ones not built.
    pub scroll_child_count: Option<usize>,
    /// Index of the first visible child of a scrollable. When a scrollable
    /// node (one with a `scroll_position`, or the
    /// [`HasImplicitScrolling`](SemanticsFlag::HasImplicitScrolling) flag)
    /// leaves it unset, the compiler fills it in from the
    /// `index_in_parent` of its first child node that is not hidden, as
    /// Flutter's `_RenderScrollSemantics` does.
    pub scroll_index: Option<usize>,
    /// This node's index among the children of its scrollable, Flutter's
    /// `indexInParent` (set by `IndexedSemantics`). Merged like the other
    /// optional fields: the parent's value wins when set.
    pub index_in_parent: Option<usize>,
    /// Length of a text field's current value.
    pub current_value_length: Option<usize>,
    /// Maximum length of a text field's value.
    pub max_value_length: Option<usize>,
    /// Heading level, 1 to 6. Zero means not a heading.
    pub heading_level: u8,
    /// The role.
    pub role: SemanticsRole,
    /// Sort key among siblings.
    pub sort_key: Option<OrdinalSortKey>,
    /// Target of a link.
    pub link_url: Option<String>,
}

impl SemanticsConfiguration {
    /// An empty configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the content fields say anything (Flutter's `hasBeenAnnotated`).
    ///
    /// An object that says nothing and is not a boundary is transparent: its
    /// children's semantics pass through it. `is_merging_semantics_of_descendants`
    /// counts as content, as in Flutter. The other shape fields do not.
    pub fn has_been_annotated(&self) -> bool {
        self.is_merging_semantics_of_descendants
            || !self.flags.is_empty()
            || !self.actions.is_empty()
            || !self.custom_actions.is_empty()
            || !self.label.is_empty()
            || !self.value.is_empty()
            || !self.increased_value.is_empty()
            || !self.decreased_value.is_empty()
            || !self.hint.is_empty()
            || !self.tooltip.is_empty()
            || !self.identifier.is_empty()
            || self.text_direction.is_some()
            || self.text_selection.is_some()
            || self.scroll_position.is_some()
            || self.scroll_extent_max.is_some()
            || self.scroll_extent_min.is_some()
            || self.scroll_child_count.is_some()
            || self.scroll_index.is_some()
            || self.index_in_parent.is_some()
            || self.current_value_length.is_some()
            || self.max_value_length.is_some()
            || self.heading_level != 0
            || self.role != SemanticsRole::None
            || self.sort_key.is_some()
            || self.link_url.is_some()
    }

    /// The actions offered, with [`is_blocking_user_actions`](Self::is_blocking_user_actions)
    /// applied.
    pub fn effective_actions(&self) -> SemanticsActions {
        if self.is_blocking_user_actions {
            self.actions.intersection(SemanticsActions::UNBLOCKED)
        } else {
            self.actions
        }
    }

    /// Whether `self` and `other` can merge into one node without losing
    /// information. Mirrors Flutter's `isCompatibleWith`.
    ///
    /// They cannot when both offer the same action, both set the same flag,
    /// both have a value, or both have a value length or max length. A
    /// configuration that says nothing is compatible with everything.
    pub fn is_compatible_with(&self, other: &Self) -> bool {
        if !self.has_been_annotated() || !other.has_been_annotated() {
            return true;
        }
        if self.actions.intersects(other.actions) {
            return false;
        }
        if self.flags.intersects(other.flags) {
            return false;
        }
        if self.max_value_length.is_some() && other.max_value_length.is_some() {
            return false;
        }
        if self.current_value_length.is_some() && other.current_value_length.is_some() {
            return false;
        }
        if !self.value.is_empty() && !other.value.is_empty() {
            return false;
        }
        true
    }

    /// Merges the content of `child` into `self`. Mirrors Flutter's `absorb`.
    ///
    /// - flags and actions are unioned (only the unblocked actions of a
    ///   child that blocks user actions), custom actions appended;
    /// - optional fields and `text_direction` keep `self`'s value when set,
    ///   otherwise take the child's;
    /// - `value`, `increased_value`, `decreased_value`, `tooltip` and
    ///   `identifier` keep `self`'s value when non-empty;
    /// - `label` and `hint` are joined with a newline. `self`'s direction is
    ///   settled first (`text_direction` takes the child's when unset); when
    ///   the child has a direction that differs, its string is wrapped in a
    ///   Unicode embedding ([`RLE`] or [`LRE`], then [`PDF`]);
    /// - `heading_level` keeps `self`'s level when non-zero; `role` keeps
    ///   `self`'s when not `None`; `sort_key` and `link_url` keep `self`'s.
    ///
    /// Shape fields (boundary, explicit children, merging, blocking, tags)
    /// are not touched.
    pub fn absorb(&mut self, child: &Self) {
        if !child.has_been_annotated() {
            return;
        }
        self.actions |= child.effective_actions();
        for action in &child.custom_actions {
            if !self.custom_actions.contains(action) {
                self.custom_actions.push(action.clone());
            }
        }
        self.flags |= child.flags;
        self.text_selection = self.text_selection.or(child.text_selection);
        self.scroll_position = self.scroll_position.or(child.scroll_position);
        self.scroll_extent_max = self.scroll_extent_max.or(child.scroll_extent_max);
        self.scroll_extent_min = self.scroll_extent_min.or(child.scroll_extent_min);
        self.scroll_index = self.scroll_index.or(child.scroll_index);
        self.scroll_child_count = self.scroll_child_count.or(child.scroll_child_count);
        self.index_in_parent = self.index_in_parent.or(child.index_in_parent);
        self.max_value_length = self.max_value_length.or(child.max_value_length);
        self.current_value_length = self.current_value_length.or(child.current_value_length);
        if self.heading_level == 0 {
            self.heading_level = child.heading_level;
        }
        self.text_direction = self.text_direction.or(child.text_direction);
        if self.sort_key.is_none() {
            self.sort_key.clone_from(&child.sort_key);
        }
        if self.link_url.is_none() {
            self.link_url.clone_from(&child.link_url);
        }
        if self.identifier.is_empty() {
            self.identifier.clone_from(&child.identifier);
        }
        self.label = concat_strings(
            &self.label,
            self.text_direction,
            &child.label,
            child.text_direction,
        );
        if self.value.is_empty() {
            self.value.clone_from(&child.value);
        }
        if self.increased_value.is_empty() {
            self.increased_value.clone_from(&child.increased_value);
        }
        if self.decreased_value.is_empty() {
            self.decreased_value.clone_from(&child.decreased_value);
        }
        if self.role == SemanticsRole::None {
            self.role = child.role;
        }
        self.hint = concat_strings(&self.hint, self.text_direction, &child.hint, child.text_direction);
        if self.tooltip.is_empty() {
            self.tooltip.clone_from(&child.tooltip);
        }
    }

    // Builder-style helpers.

    /// Sets the label.
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Sets the value.
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    /// Sets the hint.
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    /// Sets the text direction.
    pub fn with_text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = Some(direction);
        self
    }

    /// Adds a flag.
    pub fn with_flag(mut self, flag: SemanticsFlag) -> Self {
        self.flags.insert(flag);
        self
    }

    /// Adds an action.
    pub fn with_action(mut self, action: SemanticsAction) -> Self {
        self.actions.insert(action);
        self
    }

    /// Sets the sort key.
    pub fn with_sort_key(mut self, key: OrdinalSortKey) -> Self {
        self.sort_key = Some(key);
        self
    }

    /// Makes this a semantic boundary.
    pub fn boundary(mut self) -> Self {
        self.is_semantic_boundary = true;
        self
    }

    /// Adds a custom action and the [`SemanticsAction::CustomAction`] action.
    pub fn add_custom_action(&mut self, action: CustomSemanticsAction) {
        self.actions.insert(SemanticsAction::CustomAction);
        if !self.custom_actions.contains(&action) {
            self.custom_actions.push(action);
        }
    }

    /// Sets or clears the live region flag.
    pub fn set_live_region(&mut self, on: bool) {
        self.flags.set(SemanticsFlag::IsLiveRegion, on);
    }

    /// Sets or clears [`SemanticsFlag::HasImplicitScrolling`]: the
    /// scrollable scrolls on its own when accessibility focus moves to a
    /// child that is not visible (Flutter's `allowImplicitScrolling`, as in
    /// a `PageView`).
    pub fn set_has_implicit_scrolling(&mut self, on: bool) {
        self.flags.set(SemanticsFlag::HasImplicitScrolling, on);
    }

    /// Whether [`SemanticsFlag::HasImplicitScrolling`] is set.
    pub fn has_implicit_scrolling(&self) -> bool {
        self.flags.contains(SemanticsFlag::HasImplicitScrolling)
    }

    /// Sets the index among the children of a scrollable.
    pub fn with_index_in_parent(mut self, index: usize) -> Self {
        self.index_in_parent = Some(index);
        self
    }

    /// Whether the compiler fills in `scroll_index` for this node when it
    /// is unset: it scrolls (`scroll_position` is set) or has
    /// [`SemanticsFlag::HasImplicitScrolling`].
    pub fn is_scroll_container(&self) -> bool {
        self.scroll_position.is_some() || self.has_implicit_scrolling()
    }
}

/// Joins two strings the way Flutter joins labels and hints
/// (`_concatAttributedString`).
///
/// An empty `other` leaves `this`. When `other_direction` is set and differs
/// from `this_direction`, `other` is wrapped in [`RLE`]/[`LRE`] ... [`PDF`].
/// An empty `this` gives the (possibly wrapped) `other`. Otherwise the two
/// are joined with `'\n'`.
pub fn concat_strings(
    this: &str,
    this_direction: Option<TextDirection>,
    other: &str,
    other_direction: Option<TextDirection>,
) -> String {
    if other.is_empty() {
        return this.to_owned();
    }
    let other = match other_direction {
        Some(dir) if Some(dir) != this_direction => {
            let embed = match dir {
                TextDirection::Rtl => RLE,
                TextDirection::Ltr => LRE,
            };
            format!("{embed}{other}{PDF}")
        }
        _ => other.to_owned(),
    };
    if this.is_empty() {
        return other;
    }
    format!("{this}\n{other}")
}

/// Widget-level semantics annotations, as on Flutter's `Semantics` widget.
///
/// Tri-state properties are `Option<bool>`: `None` says nothing, `Some(v)`
/// sets the state. [`to_configuration`](Self::to_configuration) applies the
/// same translation as Flutter's `RenderSemanticsAnnotations`: for example
/// `checked: Some(false)` sets `hasCheckedState` and clears `isChecked`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct SemanticsProperties {
    /// Gives the annotated object its own node.
    pub container: bool,
    /// See [`SemanticsConfiguration::explicit_child_nodes`].
    pub explicit_child_nodes: bool,
    /// Enabled state.
    pub enabled: Option<bool>,
    /// Checked state.
    pub checked: Option<bool>,
    /// Mixed (tristate) checked state.
    pub mixed: Option<bool>,
    /// Selected state.
    pub selected: Option<bool>,
    /// Toggled state.
    pub toggled: Option<bool>,
    /// Expanded state.
    pub expanded: Option<bool>,
    /// Required state.
    pub required: Option<bool>,
    /// Button.
    pub button: Option<bool>,
    /// Link.
    pub link: Option<bool>,
    /// Header.
    pub header: Option<bool>,
    /// Text field.
    pub text_field: Option<bool>,
    /// Slider.
    pub slider: Option<bool>,
    /// Keyboard key.
    pub keyboard_key: Option<bool>,
    /// Read only.
    pub read_only: Option<bool>,
    /// Focusable.
    pub focusable: Option<bool>,
    /// Focused.
    pub focused: Option<bool>,
    /// In a mutually exclusive group.
    pub in_mutually_exclusive_group: Option<bool>,
    /// Obscured.
    pub obscured: Option<bool>,
    /// Multiline.
    pub multiline: Option<bool>,
    /// Scopes a route.
    pub scopes_route: Option<bool>,
    /// Names a route.
    pub names_route: Option<bool>,
    /// Hidden.
    pub hidden: Option<bool>,
    /// Image.
    pub image: Option<bool>,
    /// Live region.
    pub live_region: Option<bool>,
    /// Label.
    pub label: Option<String>,
    /// Value.
    pub value: Option<String>,
    /// Increased value.
    pub increased_value: Option<String>,
    /// Decreased value.
    pub decreased_value: Option<String>,
    /// Hint.
    pub hint: Option<String>,
    /// Tooltip.
    pub tooltip: Option<String>,
    /// Identifier.
    pub identifier: Option<String>,
    /// Text direction.
    pub text_direction: Option<TextDirection>,
    /// Sort key.
    pub sort_key: Option<OrdinalSortKey>,
    /// Heading level.
    pub heading_level: Option<u8>,
    /// Role.
    pub role: Option<SemanticsRole>,
    /// Current value length.
    pub current_value_length: Option<usize>,
    /// Max value length.
    pub max_value_length: Option<usize>,
    /// Link target.
    pub link_url: Option<String>,
    /// Actions with a handler. Flutter passes callbacks (`onTap`); here the
    /// handler is the source object, found by key when the action arrives.
    pub actions: SemanticsActions,
    /// Custom actions.
    pub custom_actions: Vec<CustomSemanticsAction>,
}

impl SemanticsProperties {
    /// Applies these properties to `config`.
    pub fn apply_to(&self, config: &mut SemanticsConfiguration) {
        use SemanticsFlag as F;
        let flags = &mut config.flags;
        let mut pair = |has: F, is: F, value: Option<bool>| {
            if let Some(v) = value {
                flags.insert(has);
                flags.set(is, v);
            }
        };
        pair(F::HasEnabledState, F::IsEnabled, self.enabled);
        pair(F::HasCheckedState, F::IsChecked, self.checked);
        pair(F::HasCheckedState, F::IsCheckStateMixed, self.mixed);
        pair(F::HasToggledState, F::IsToggled, self.toggled);
        pair(F::HasExpandedState, F::IsExpanded, self.expanded);
        pair(F::HasRequiredState, F::IsRequired, self.required);
        pair(F::HasSelectedState, F::IsSelected, self.selected);
        let simple = [
            (F::IsButton, self.button),
            (F::IsLink, self.link),
            (F::IsHeader, self.header),
            (F::IsTextField, self.text_field),
            (F::IsSlider, self.slider),
            (F::IsKeyboardKey, self.keyboard_key),
            (F::IsReadOnly, self.read_only),
            (F::IsFocusable, self.focusable),
            (F::IsFocused, self.focused),
            (F::IsInMutuallyExclusiveGroup, self.in_mutually_exclusive_group),
            (F::IsObscured, self.obscured),
            (F::IsMultiline, self.multiline),
            (F::ScopesRoute, self.scopes_route),
            (F::NamesRoute, self.names_route),
            (F::IsHidden, self.hidden),
            (F::IsImage, self.image),
            (F::IsLiveRegion, self.live_region),
        ];
        for (flag, value) in simple {
            if let Some(v) = value {
                config.flags.set(flag, v);
            }
        }
        config.is_semantic_boundary |= self.container;
        config.explicit_child_nodes |= self.explicit_child_nodes;
        let strings = [
            (&mut config.label, &self.label),
            (&mut config.value, &self.value),
            (&mut config.increased_value, &self.increased_value),
            (&mut config.decreased_value, &self.decreased_value),
            (&mut config.hint, &self.hint),
            (&mut config.tooltip, &self.tooltip),
            (&mut config.identifier, &self.identifier),
        ];
        for (target, source) in strings {
            if let Some(s) = source {
                target.clone_from(s);
            }
        }
        if self.text_direction.is_some() {
            config.text_direction = self.text_direction;
        }
        if self.sort_key.is_some() {
            config.sort_key.clone_from(&self.sort_key);
        }
        if let Some(level) = self.heading_level {
            config.heading_level = level;
        }
        if let Some(role) = self.role {
            config.role = role;
        }
        if self.current_value_length.is_some() {
            config.current_value_length = self.current_value_length;
        }
        if self.max_value_length.is_some() {
            config.max_value_length = self.max_value_length;
        }
        if self.link_url.is_some() {
            config.link_url.clone_from(&self.link_url);
        }
        config.actions |= self.actions;
        for action in &self.custom_actions {
            config.add_custom_action(action.clone());
        }
    }

    /// A new configuration with these properties.
    pub fn to_configuration(&self) -> SemanticsConfiguration {
        let mut config = SemanticsConfiguration::new();
        self.apply_to(&mut config);
        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labelled(label: &str, dir: Option<TextDirection>) -> SemanticsConfiguration {
        SemanticsConfiguration {
            label: label.into(),
            text_direction: dir,
            ..Default::default()
        }
    }

    const LTR: Option<TextDirection> = Some(TextDirection::Ltr);
    const RTL: Option<TextDirection> = Some(TextDirection::Rtl);

    #[test]
    fn label_join_same_direction() {
        let mut a = labelled("Hello", LTR);
        a.absorb(&labelled("World", LTR));
        assert_eq!(a.label, "Hello\nWorld");
        assert_eq!(a.text_direction, LTR);
    }

    #[test]
    fn label_join_rtl_child_in_ltr_parent() {
        let mut a = labelled("Hello", LTR);
        a.absorb(&labelled("שלום", RTL));
        assert_eq!(a.label, "Hello\n\u{202B}שלום\u{202C}");
    }

    #[test]
    fn label_join_ltr_child_in_rtl_parent() {
        let mut a = labelled("שלום", RTL);
        a.absorb(&labelled("Hello", LTR));
        assert_eq!(a.label, "שלום\n\u{202A}Hello\u{202C}");
    }

    #[test]
    fn label_join_parent_without_direction_takes_childs_first() {
        // Flutter settles `textDirection ??= child.textDirection` before
        // joining, so no embedding is added.
        let mut a = labelled("Hello", None);
        a.absorb(&labelled("World", RTL));
        assert_eq!(a.label, "Hello\nWorld");
        assert_eq!(a.text_direction, RTL);
    }

    #[test]
    fn label_join_child_without_direction_is_plain() {
        let mut a = labelled("Hello", RTL);
        a.absorb(&labelled("World", None));
        assert_eq!(a.label, "Hello\nWorld");
    }

    #[test]
    fn label_join_into_empty_label_keeps_embedding() {
        let mut a = SemanticsConfiguration {
            text_direction: LTR,
            flags: SemanticsFlag::IsButton.into(),
            ..Default::default()
        };
        a.absorb(&labelled("World", RTL));
        assert_eq!(a.label, "\u{202B}World\u{202C}");
        let mut b = labelled("Hello", LTR);
        b.absorb(&SemanticsConfiguration {
            flags: SemanticsFlag::IsImage.into(),
            ..Default::default()
        });
        assert_eq!(b.label, "Hello");
    }

    #[test]
    fn value_first_non_empty_wins_and_hint_joins() {
        let mut a = SemanticsConfiguration {
            hint: "double tap".into(),
            ..Default::default()
        };
        let child = SemanticsConfiguration {
            value: "50%".into(),
            hint: "to adjust".into(),
            increased_value: "60%".into(),
            tooltip: "volume".into(),
            ..Default::default()
        };
        a.absorb(&child);
        assert_eq!(a.value, "50%");
        assert_eq!(a.increased_value, "60%");
        assert_eq!(a.hint, "double tap\nto adjust");
        assert_eq!(a.tooltip, "volume");
        let other = SemanticsConfiguration {
            value: "10%".into(),
            tooltip: "other".into(),
            ..Default::default()
        };
        a.absorb(&other);
        assert_eq!(a.value, "50%");
        assert_eq!(a.tooltip, "volume");
    }

    #[test]
    fn absorb_unions_flags_and_actions_and_keeps_first_optional() {
        let mut a = SemanticsConfiguration::new()
            .with_flag(SemanticsFlag::IsButton)
            .with_action(SemanticsAction::Tap);
        a.scroll_position = Some(1.0);
        a.heading_level = 2;
        let mut child = SemanticsConfiguration::new()
            .with_flag(SemanticsFlag::IsEnabled)
            .with_action(SemanticsAction::LongPress)
            .with_sort_key(OrdinalSortKey::new(3.0));
        child.scroll_position = Some(9.0);
        child.scroll_extent_max = Some(100.0);
        child.heading_level = 4;
        child.role = SemanticsRole::Tab;
        child.add_custom_action(CustomSemanticsAction::new("archive"));
        a.absorb(&child);
        assert_eq!(a.flags, SemanticsFlag::IsButton | SemanticsFlag::IsEnabled);
        assert_eq!(
            a.actions,
            SemanticsAction::Tap | SemanticsAction::LongPress | SemanticsAction::CustomAction
        );
        assert_eq!(a.scroll_position, Some(1.0));
        assert_eq!(a.scroll_extent_max, Some(100.0));
        assert_eq!(a.heading_level, 2);
        assert_eq!(a.role, SemanticsRole::Tab);
        assert_eq!(a.sort_key, Some(OrdinalSortKey::new(3.0)));
        assert_eq!(a.custom_actions, vec![CustomSemanticsAction::new("archive")]);
    }

    #[test]
    fn absorb_of_blocking_child_keeps_only_unblocked_actions() {
        let mut a = SemanticsConfiguration::new().with_label("a");
        let mut child = SemanticsConfiguration::new()
            .with_action(SemanticsAction::Tap)
            .with_action(SemanticsAction::DidGainAccessibilityFocus);
        child.is_blocking_user_actions = true;
        a.absorb(&child);
        assert_eq!(a.actions, SemanticsAction::DidGainAccessibilityFocus.into());
    }

    #[test]
    fn absorb_of_empty_child_is_noop() {
        let mut a = labelled("x", LTR);
        let before = a.clone();
        a.absorb(&SemanticsConfiguration {
            is_semantic_boundary: true,
            ..Default::default()
        });
        assert_eq!(a, before);
    }

    #[test]
    fn compatibility_rules() {
        let tap = SemanticsConfiguration::new().with_action(SemanticsAction::Tap);
        let button = SemanticsConfiguration::new().with_flag(SemanticsFlag::IsButton);
        let label = labelled("x", None);
        let empty = SemanticsConfiguration::new();
        assert!(tap.is_compatible_with(&button));
        assert!(tap.is_compatible_with(&label));
        assert!(!tap.is_compatible_with(&tap.clone()));
        assert!(!button.is_compatible_with(&button.clone()));
        assert!(empty.is_compatible_with(&tap));
        assert!(tap.is_compatible_with(&empty));
        let v1 = SemanticsConfiguration::new().with_value("1");
        assert!(!v1.is_compatible_with(&v1.clone()));
        assert!(label.is_compatible_with(&label.clone()));
        let len = SemanticsConfiguration {
            max_value_length: Some(3),
            ..Default::default()
        };
        assert!(!len.is_compatible_with(&len.clone()));
        let cur = SemanticsConfiguration {
            current_value_length: Some(3),
            ..Default::default()
        };
        assert!(!cur.is_compatible_with(&cur.clone()));
        assert!(len.is_compatible_with(&cur));
    }

    #[test]
    fn annotation_ignores_shape_fields() {
        let c = SemanticsConfiguration {
            is_semantic_boundary: true,
            explicit_child_nodes: true,
            is_blocking_semantics_of_previously_painted_nodes: true,
            tags_for_children: vec![SemanticsTag::new("t")],
            ..Default::default()
        };
        assert!(!c.has_been_annotated());
        let m = SemanticsConfiguration {
            is_merging_semantics_of_descendants: true,
            ..Default::default()
        };
        assert!(m.has_been_annotated());
        assert!(labelled("", LTR).has_been_annotated());
    }

    #[test]
    fn properties_translate_like_flutter() {
        let props = SemanticsProperties {
            container: true,
            enabled: Some(false),
            checked: Some(true),
            button: Some(true),
            label: Some("Accept".into()),
            actions: SemanticsAction::Tap.into(),
            custom_actions: vec![CustomSemanticsAction::new("more")],
            ..Default::default()
        };
        let c = props.to_configuration();
        assert!(c.is_semantic_boundary);
        assert_eq!(
            c.flags,
            SemanticsFlag::HasEnabledState
                | SemanticsFlag::HasCheckedState
                | SemanticsFlag::IsChecked
                | SemanticsFlag::IsButton
        );
        assert_eq!(c.label, "Accept");
        assert_eq!(c.actions, SemanticsAction::Tap | SemanticsAction::CustomAction);
        assert_eq!(c.custom_actions.len(), 1);
    }

    #[test]
    fn concat_helper() {
        assert_eq!(concat_strings("", LTR, "", RTL), "");
        assert_eq!(concat_strings("a", LTR, "", RTL), "a");
        assert_eq!(concat_strings("", None, "b", None), "b");
        assert_eq!(concat_strings("a", None, "b", LTR), "a\n\u{202A}b\u{202C}");
    }
}
