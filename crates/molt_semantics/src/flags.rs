//! Semantics flags and actions as hand-written bitsets.
//!
//! Mirrors `dart:ui`'s `SemanticsFlag` and `SemanticsAction`. Each single
//! value is an enum variant whose discriminant is its bit, with the same bit
//! positions as Flutter, and each set is a newtype over the integer.

/// Generates a single-value enum and a bitset type over it.
macro_rules! bitset {
    (
        $(#[$enum_meta:meta])*
        enum $Enum:ident;
        $(#[$set_meta:meta])*
        set $Set:ident($Int:ident);
        $( $(#[$var_meta:meta])* $Variant:ident = $bit:expr, $name:literal; )+
    ) => {
        $(#[$enum_meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr($Int)]
        pub enum $Enum {
            $( $(#[$var_meta])* $Variant = 1 << $bit, )+
        }

        impl $Enum {
            /// Every value, in bit order.
            pub const ALL: &'static [Self] = &[ $( Self::$Variant, )+ ];

            /// The bit this value occupies.
            pub const fn bits(self) -> $Int {
                self as $Int
            }

            /// Flutter's name for the value, such as `isButton` or `tap`.
            pub const fn name(self) -> &'static str {
                match self {
                    $( Self::$Variant => $name, )+
                }
            }

            /// The value with Flutter's name `name`.
            pub fn from_name(name: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|v| v.name() == name)
            }

            /// The value whose bit is exactly `bits`.
            pub fn from_bits(bits: $Int) -> Option<Self> {
                Self::ALL.iter().copied().find(|v| v.bits() == bits)
            }
        }

        $(#[$set_meta])*
        #[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
        pub struct $Set($Int);

        impl $Set {
            /// The empty set.
            pub const EMPTY: Self = Self(0);
            /// Every known value.
            pub const ALL: Self = Self(0 $( | (1 << $bit) )+);

            /// The raw bits.
            pub const fn bits(self) -> $Int {
                self.0
            }

            /// The set with exactly these bits, or `None` if an unknown bit is set.
            pub const fn from_bits(bits: $Int) -> Option<Self> {
                if bits & !Self::ALL.0 == 0 { Some(Self(bits)) } else { None }
            }

            /// The set with these bits, dropping unknown ones.
            pub const fn from_bits_truncate(bits: $Int) -> Self {
                Self(bits & Self::ALL.0)
            }

            /// Whether the set is empty.
            pub const fn is_empty(self) -> bool {
                self.0 == 0
            }

            /// Number of values in the set.
            pub const fn len(self) -> u32 {
                self.0.count_ones()
            }

            /// Whether `value` is in the set.
            pub const fn contains(self, value: $Enum) -> bool {
                self.0 & value.bits() != 0
            }

            /// Whether every value of `other` is in the set.
            pub const fn contains_all(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }

            /// Whether the two sets share a value.
            pub const fn intersects(self, other: Self) -> bool {
                self.0 & other.0 != 0
            }

            /// Adds `value`.
            pub fn insert(&mut self, value: $Enum) {
                self.0 |= value.bits();
            }

            /// Removes `value`.
            pub fn remove(&mut self, value: $Enum) {
                self.0 &= !value.bits();
            }

            /// Adds or removes `value`.
            pub fn set(&mut self, value: $Enum, on: bool) {
                if on { self.insert(value) } else { self.remove(value) }
            }

            /// The set with `value` added.
            pub const fn with(self, value: $Enum) -> Self {
                Self(self.0 | value.bits())
            }

            /// Values in either set.
            pub const fn union(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }

            /// Values in both sets.
            pub const fn intersection(self, other: Self) -> Self {
                Self(self.0 & other.0)
            }

            /// Values in `self` but not in `other`.
            pub const fn difference(self, other: Self) -> Self {
                Self(self.0 & !other.0)
            }

            /// The values in the set, in bit order.
            pub fn iter(self) -> impl Iterator<Item = $Enum> {
                $Enum::ALL.iter().copied().filter(move |v| self.contains(*v))
            }
        }

        impl From<$Enum> for $Set {
            fn from(value: $Enum) -> Self {
                Self(value.bits())
            }
        }

        impl FromIterator<$Enum> for $Set {
            fn from_iter<I: IntoIterator<Item = $Enum>>(iter: I) -> Self {
                iter.into_iter().fold(Self::EMPTY, Self::with)
            }
        }

        impl std::ops::BitOr for $Set {
            type Output = Self;
            fn bitor(self, rhs: Self) -> Self {
                self.union(rhs)
            }
        }

        impl std::ops::BitOr<$Enum> for $Set {
            type Output = Self;
            fn bitor(self, rhs: $Enum) -> Self {
                self.with(rhs)
            }
        }

        impl std::ops::BitOr for $Enum {
            type Output = $Set;
            fn bitor(self, rhs: Self) -> $Set {
                $Set::from(self).with(rhs)
            }
        }

        impl std::ops::BitOrAssign for $Set {
            fn bitor_assign(&mut self, rhs: Self) {
                self.0 |= rhs.0;
            }
        }

        impl std::ops::BitOrAssign<$Enum> for $Set {
            fn bitor_assign(&mut self, rhs: $Enum) {
                self.insert(rhs);
            }
        }

        impl std::fmt::Debug for $Set {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_set().entries(self.iter().map(|v| v.name())).finish()
            }
        }
    };
}

bitset! {
    /// One boolean property of a semantics node. Mirrors `dart:ui`'s `SemanticsFlag`.
    enum SemanticsFlag;
    /// A set of [`SemanticsFlag`]s.
    set SemanticsFlags(u64);
    /// The node has a checked state (checkbox, radio button).
    HasCheckedState = 0, "hasCheckedState";
    /// The node is checked. Only meaningful with [`HasCheckedState`](Self::HasCheckedState).
    IsChecked = 1, "isChecked";
    /// The node is selected.
    IsSelected = 2, "isSelected";
    /// The node is a button.
    IsButton = 3, "isButton";
    /// The node is an editable text field.
    IsTextField = 4, "isTextField";
    /// The node has input focus.
    IsFocused = 5, "isFocused";
    /// The node has an enabled state.
    HasEnabledState = 6, "hasEnabledState";
    /// The node is enabled. Only meaningful with [`HasEnabledState`](Self::HasEnabledState).
    IsEnabled = 7, "isEnabled";
    /// Only one node of the group can be checked (radio group).
    IsInMutuallyExclusiveGroup = 8, "isInMutuallyExclusiveGroup";
    /// The node is a header.
    IsHeader = 9, "isHeader";
    /// The node's value is obscured (password field).
    IsObscured = 10, "isObscured";
    /// The node starts a new route scope.
    ScopesRoute = 11, "scopesRoute";
    /// The node's label names its route.
    NamesRoute = 12, "namesRoute";
    /// The node is hidden: off screen or clipped away.
    IsHidden = 13, "isHidden";
    /// The node is an image.
    IsImage = 14, "isImage";
    /// Changes to the node are announced.
    IsLiveRegion = 15, "isLiveRegion";
    /// The node has an on/off state (switch).
    HasToggledState = 16, "hasToggledState";
    /// The node is on. Only meaningful with [`HasToggledState`](Self::HasToggledState).
    IsToggled = 17, "isToggled";
    /// The node scrolls implicitly (its children are scrolled into view by the platform).
    HasImplicitScrolling = 18, "hasImplicitScrolling";
    /// The text field is multiline.
    IsMultiline = 19, "isMultiline";
    /// The text field is read only.
    IsReadOnly = 20, "isReadOnly";
    /// The node can take input focus.
    IsFocusable = 21, "isFocusable";
    /// The node is a link.
    IsLink = 22, "isLink";
    /// The node is a slider.
    IsSlider = 23, "isSlider";
    /// The node is a key of an on-screen keyboard.
    IsKeyboardKey = 24, "isKeyboardKey";
    /// The checkbox is in the mixed (tristate) state.
    IsCheckStateMixed = 25, "isCheckStateMixed";
    /// The node has an expanded state.
    HasExpandedState = 26, "hasExpandedState";
    /// The node is expanded. Only meaningful with [`HasExpandedState`](Self::HasExpandedState).
    IsExpanded = 27, "isExpanded";
    /// The node has a selected state.
    HasSelectedState = 28, "hasSelectedState";
    /// The node has a required state (form field).
    HasRequiredState = 29, "hasRequiredState";
    /// The node is required. Only meaningful with [`HasRequiredState`](Self::HasRequiredState).
    IsRequired = 30, "isRequired";
}

bitset! {
    /// One action a semantics node supports. Mirrors `dart:ui`'s `SemanticsAction`.
    enum SemanticsAction;
    /// A set of [`SemanticsAction`]s.
    set SemanticsActions(u32);
    /// Primary activation, such as a tap.
    Tap = 0, "tap";
    /// Long press.
    LongPress = 1, "longPress";
    /// Scroll so that content to the right comes into view.
    ScrollLeft = 2, "scrollLeft";
    /// Scroll so that content to the left comes into view.
    ScrollRight = 3, "scrollRight";
    /// Scroll so that content below comes into view.
    ScrollUp = 4, "scrollUp";
    /// Scroll so that content above comes into view.
    ScrollDown = 5, "scrollDown";
    /// Increase the value (slider).
    Increase = 6, "increase";
    /// Decrease the value (slider).
    Decrease = 7, "decrease";
    /// Scroll the node into view.
    ShowOnScreen = 8, "showOnScreen";
    /// Move the text cursor forward by one character.
    MoveCursorForwardByCharacter = 9, "moveCursorForwardByCharacter";
    /// Move the text cursor backward by one character.
    MoveCursorBackwardByCharacter = 10, "moveCursorBackwardByCharacter";
    /// Set the text selection.
    SetSelection = 11, "setSelection";
    /// Copy the selection.
    Copy = 12, "copy";
    /// Cut the selection.
    Cut = 13, "cut";
    /// Paste.
    Paste = 14, "paste";
    /// The node received accessibility focus.
    DidGainAccessibilityFocus = 15, "didGainAccessibilityFocus";
    /// The node lost accessibility focus.
    DidLoseAccessibilityFocus = 16, "didLoseAccessibilityFocus";
    /// A custom action. The argument names which one.
    CustomAction = 17, "customAction";
    /// Dismiss the node (snack bar, dialog).
    Dismiss = 18, "dismiss";
    /// Move the text cursor forward by one word.
    MoveCursorForwardByWord = 19, "moveCursorForwardByWord";
    /// Move the text cursor backward by one word.
    MoveCursorBackwardByWord = 20, "moveCursorBackwardByWord";
    /// Replace the text.
    SetText = 21, "setText";
    /// Request input focus.
    Focus = 22, "focus";
    /// Scroll to an offset.
    ScrollToOffset = 23, "scrollToOffset";
    /// Expand the node.
    Expand = 24, "expand";
    /// Collapse the node.
    Collapse = 25, "collapse";
}

impl SemanticsActions {
    /// Actions that still work while user actions are blocked (Flutter's
    /// `_kUnblockedUserActions`): only accessibility focus changes.
    pub const UNBLOCKED: Self = Self(
        SemanticsAction::DidGainAccessibilityFocus.bits() | SemanticsAction::DidLoseAccessibilityFocus.bits(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_bits_match_flutter() {
        assert_eq!(SemanticsFlag::ALL.len(), 31);
        assert_eq!(SemanticsFlag::HasCheckedState.bits(), 1);
        assert_eq!(SemanticsFlag::IsButton.bits(), 8);
        assert_eq!(SemanticsFlag::IsHidden.bits(), 1 << 13);
        assert_eq!(SemanticsFlag::IsRequired.bits(), 1 << 30);
        for (i, flag) in SemanticsFlag::ALL.iter().enumerate() {
            assert_eq!(flag.bits(), 1 << i, "{flag:?}");
        }
    }

    #[test]
    fn action_bits_match_flutter() {
        assert_eq!(SemanticsAction::ALL.len(), 26);
        assert_eq!(SemanticsAction::Tap.bits(), 1);
        assert_eq!(SemanticsAction::ShowOnScreen.bits(), 1 << 8);
        assert_eq!(SemanticsAction::CustomAction.bits(), 1 << 17);
        assert_eq!(SemanticsAction::ScrollToOffset.bits(), 1 << 23);
        for (i, action) in SemanticsAction::ALL.iter().enumerate() {
            assert_eq!(action.bits(), 1 << i, "{action:?}");
        }
    }

    #[test]
    fn flag_round_trips() {
        let mut all = SemanticsFlags::EMPTY;
        for &flag in SemanticsFlag::ALL {
            let set = SemanticsFlags::from(flag);
            assert!(set.contains(flag));
            assert_eq!(set.len(), 1);
            assert_eq!(SemanticsFlags::from_bits(set.bits()), Some(set));
            assert_eq!(SemanticsFlag::from_bits(flag.bits()), Some(flag));
            assert_eq!(SemanticsFlag::from_name(flag.name()), Some(flag));
            assert_eq!(set.iter().collect::<Vec<_>>(), vec![flag]);
            all.insert(flag);
        }
        assert_eq!(all, SemanticsFlags::ALL);
        assert_eq!(all.iter().collect::<Vec<_>>(), SemanticsFlag::ALL);
        assert_eq!(SemanticsFlags::from_bits(1 << 31), None);
        assert_eq!(
            SemanticsFlags::from_bits_truncate((1 << 31) | 8),
            SemanticsFlag::IsButton.into()
        );
    }

    #[test]
    fn action_round_trips() {
        let mut all = SemanticsActions::EMPTY;
        for &action in SemanticsAction::ALL {
            let set = SemanticsActions::from(action);
            assert!(set.contains(action));
            assert_eq!(SemanticsActions::from_bits(set.bits()), Some(set));
            assert_eq!(SemanticsAction::from_bits(action.bits()), Some(action));
            assert_eq!(SemanticsAction::from_name(action.name()), Some(action));
            all |= action;
        }
        assert_eq!(all, SemanticsActions::ALL);
        assert_eq!(SemanticsActions::from_bits(1 << 26), None);
        assert_eq!(SemanticsAction::from_bits(3), None);
        assert_eq!(SemanticsAction::from_name("nope"), None);
    }

    #[test]
    fn set_operations() {
        let mut a = SemanticsActions::EMPTY;
        assert!(a.is_empty());
        a.insert(SemanticsAction::Tap);
        a.set(SemanticsAction::LongPress, true);
        assert_eq!(a, SemanticsAction::Tap | SemanticsAction::LongPress);
        a.set(SemanticsAction::Tap, false);
        assert_eq!(a, SemanticsAction::LongPress.into());
        let b = SemanticsActions::from_iter([SemanticsAction::LongPress, SemanticsAction::Copy]);
        assert!(a.intersects(b));
        assert!(b.contains_all(a));
        assert_eq!(b.difference(a), SemanticsAction::Copy.into());
        assert_eq!(b.intersection(a), a);
        assert_eq!(format!("{b:?}"), r#"{"longPress", "copy"}"#);
        assert!(SemanticsActions::UNBLOCKED.contains(SemanticsAction::DidGainAccessibilityFocus));
        assert_eq!(SemanticsActions::UNBLOCKED.len(), 2);
    }
}
