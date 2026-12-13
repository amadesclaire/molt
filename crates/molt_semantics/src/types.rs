//! Small value types used by configurations and nodes.

use std::borrow::Cow;
use std::cmp::Ordering;

use molt_core::Offset;

use crate::flags::SemanticsAction;

/// What kind of widget a node stands for, beyond what flags say.
///
/// Mirrors `dart:ui`'s `SemanticsRole`. Platforms that lack a role fall back
/// to the flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum SemanticsRole {
    /// No particular role.
    #[default]
    None,
    Tab,
    TabBar,
    TabPanel,
    Dialog,
    AlertDialog,
    Table,
    Cell,
    Row,
    ColumnHeader,
    DragHandle,
    SpinButton,
    ComboBox,
    MenuBar,
    Menu,
    MenuItem,
    MenuItemCheckbox,
    MenuItemRadio,
    List,
    ListItem,
    Form,
    Tooltip,
    LoadingSpinner,
    ProgressBar,
    HotKey,
    RadioGroup,
    Status,
    Alert,
    Complementary,
    ContentInfo,
    Main,
    Navigation,
    Region,
}

impl SemanticsRole {
    /// Flutter's name for the role, such as `tabBar`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Tab => "tab",
            Self::TabBar => "tabBar",
            Self::TabPanel => "tabPanel",
            Self::Dialog => "dialog",
            Self::AlertDialog => "alertDialog",
            Self::Table => "table",
            Self::Cell => "cell",
            Self::Row => "row",
            Self::ColumnHeader => "columnHeader",
            Self::DragHandle => "dragHandle",
            Self::SpinButton => "spinButton",
            Self::ComboBox => "comboBox",
            Self::MenuBar => "menuBar",
            Self::Menu => "menu",
            Self::MenuItem => "menuItem",
            Self::MenuItemCheckbox => "menuItemCheckbox",
            Self::MenuItemRadio => "menuItemRadio",
            Self::List => "list",
            Self::ListItem => "listItem",
            Self::Form => "form",
            Self::Tooltip => "tooltip",
            Self::LoadingSpinner => "loadingSpinner",
            Self::ProgressBar => "progressBar",
            Self::HotKey => "hotKey",
            Self::RadioGroup => "radioGroup",
            Self::Status => "status",
            Self::Alert => "alert",
            Self::Complementary => "complementary",
            Self::ContentInfo => "contentInfo",
            Self::Main => "main",
            Self::Navigation => "navigation",
            Self::Region => "region",
        }
    }
}

/// A label attached to nodes so that an ancestor can treat them specially.
///
/// Mirrors Flutter's `SemanticsTag`. Tags are compared by name. Viewports,
/// for example, tag children that must not scroll with the content.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticsTag(pub Cow<'static, str>);

impl SemanticsTag {
    /// A tag with a static name, usable in `const` items.
    pub const fn new_static(name: &'static str) -> Self {
        Self(Cow::Borrowed(name))
    }

    /// A tag with any name.
    pub fn new(name: impl Into<String>) -> Self {
        Self(Cow::Owned(name.into()))
    }

    /// The tag's name.
    pub fn name(&self) -> &str {
        &self.0
    }
}

/// A sort key that orders siblings by a number.
///
/// Mirrors Flutter's `OrdinalSortKey`. Keys only compare with keys of the
/// same `name`. Siblings with keys sort among themselves in ascending
/// `order`; siblings without keys keep the geometric order. Comparison uses
/// [`f64::total_cmp`], so a NaN order sorts last instead of panicking.
#[derive(Clone, Debug, PartialEq)]
pub struct OrdinalSortKey {
    /// The position. Lower comes first.
    pub order: f64,
    /// Keys with different names are not compared with each other.
    pub name: Option<String>,
}

impl OrdinalSortKey {
    /// A key with `order` and no name.
    pub const fn new(order: f64) -> Self {
        Self { order, name: None }
    }

    /// A key with `order` in the group `name`.
    pub fn named(order: f64, name: impl Into<String>) -> Self {
        Self {
            order,
            name: Some(name.into()),
        }
    }

    /// Orders two keys by `order`.
    pub fn compare(&self, other: &Self) -> Ordering {
        self.order.total_cmp(&other.order)
    }
}

/// A text selection, as character offsets.
///
/// `base` is where the selection started and `extent` where it ends, so
/// `extent < base` is a backward selection. A collapsed selection is a cursor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextSelection {
    /// Where the selection started.
    pub base: usize,
    /// Where the selection ends.
    pub extent: usize,
}

impl TextSelection {
    /// A selection from `base` to `extent`.
    pub const fn new(base: usize, extent: usize) -> Self {
        Self { base, extent }
    }

    /// A cursor at `offset`.
    pub const fn collapsed(offset: usize) -> Self {
        Self::new(offset, offset)
    }
}

/// A user-defined action shown in the platform's action menu.
///
/// Mirrors Flutter's `CustomSemanticsAction`. Either a new action with a
/// `label`, or a new `hint` for a standard action (`override_action`).
/// [`SemanticsOwner`](crate::SemanticsOwner) gives each distinct value a
/// stable `u32` id, which is what the platform sends back.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CustomSemanticsAction {
    /// The text shown for a new action. Empty for an override.
    pub label: String,
    /// The hint that replaces the platform's default hint for `override_action`.
    pub hint: String,
    /// The standard action whose hint is replaced.
    pub override_action: Option<SemanticsAction>,
}

impl CustomSemanticsAction {
    /// A new action called `label`.
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            hint: String::new(),
            override_action: None,
        }
    }

    /// A replacement `hint` for the standard `action`.
    pub fn overriding(hint: impl Into<String>, action: SemanticsAction) -> Self {
        Self {
            label: String::new(),
            hint: hint.into(),
            override_action: Some(action),
        }
    }
}

/// The argument the platform sends with an action.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ActionArgs {
    /// No argument.
    #[default]
    None,
    /// For the cursor movement actions: whether to extend the selection.
    ExtendSelection(bool),
    /// For [`SemanticsAction::SetSelection`].
    SetSelection(TextSelection),
    /// For [`SemanticsAction::SetText`].
    SetText(String),
    /// For [`SemanticsAction::ScrollToOffset`], in the node's coordinates.
    ScrollToOffset(Offset),
    /// For [`SemanticsAction::CustomAction`]: the custom action's id.
    CustomAction(u32),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_key_compare_is_total() {
        let a = OrdinalSortKey::new(1.0);
        let b = OrdinalSortKey::new(2.0);
        assert_eq!(a.compare(&b), Ordering::Less);
        assert_eq!(OrdinalSortKey::new(f64::NAN).compare(&b), Ordering::Greater);
        assert_eq!(OrdinalSortKey::named(1.0, "x").name.as_deref(), Some("x"));
    }

    #[test]
    fn tags_compare_by_name() {
        const T: SemanticsTag = SemanticsTag::new_static("pinned");
        assert_eq!(T, SemanticsTag::new("pinned"));
        assert_eq!(T.name(), "pinned");
    }

    #[test]
    fn role_names() {
        assert_eq!(SemanticsRole::default().name(), "none");
        assert_eq!(SemanticsRole::MenuItemCheckbox.name(), "menuItemCheckbox");
    }
}
