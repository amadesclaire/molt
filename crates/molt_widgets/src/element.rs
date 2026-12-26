//! Element storage: the long-lived instances that widgets configure.

use std::any::TypeId;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use molt_render::RenderId;

use crate::widget::{AnyState, Widget};

molt_core::slotmap::new_key_type! {
    /// Handle to an element in a [`BuildOwner`](crate::BuildOwner).
    ///
    /// Ids are generational: once an element is unmounted its id stays dead,
    /// and every lookup with it reports nothing.
    pub struct ElementId;
}

/// Inherited widget type to the nearest element of that type, shared down
/// the tree and copied only at inherited elements.
pub(crate) type InheritedMap = HashMap<TypeId, ElementId>;

/// Where an element is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lifecycle {
    /// Mounted and part of the tree.
    Active,
    /// Removed from the tree during this build, waiting to be unmounted at
    /// the end of it or to be put back with a global key.
    Inactive,
}

/// What kind of element this is, with the kind-specific data.
pub(crate) enum ElementKind {
    Stateless,
    Stateful {
        /// `None` only while a state method runs.
        state: Option<Box<dyn AnyState>>,
        /// An inherited dependency changed: call `did_change_dependencies`
        /// before the next build.
        did_change_dependencies: bool,
    },
    Inherited {
        /// Elements that called `depend_on` for this one and are active.
        dependents: HashSet<ElementId>,
    },
    Render {
        /// The render object this element owns. Null until it is created
        /// during mount.
        render: RenderId,
    },
    ParentData,
}

impl ElementKind {
    pub(crate) fn render_id(&self) -> Option<RenderId> {
        match self {
            Self::Render { render } => Some(*render),
            _ => None,
        }
    }
}

/// One element of the element tree.
pub(crate) struct ElementNode {
    pub(crate) widget: Widget,
    pub(crate) kind: ElementKind,
    pub(crate) lifecycle: Lifecycle,
    /// Needs to be rebuilt.
    pub(crate) dirty: bool,
    /// Sits on the owner's dirty list.
    pub(crate) in_dirty_list: bool,
    /// Number of ancestors.
    pub(crate) depth: usize,
    /// Inherited elements above this one, by widget type. `None` while
    /// inactive.
    pub(crate) inherited: Option<Rc<InheritedMap>>,
    /// Inherited elements this one depends on. Kept after deactivation so
    /// activation knows there were some, as in Flutter.
    pub(crate) dependencies: HashSet<ElementId>,
    /// `depend_on` was called for a type with no ancestor.
    pub(crate) had_unsatisfied_dependencies: bool,
}

impl ElementNode {
    pub(crate) fn new(widget: Widget, kind: ElementKind, depth: usize) -> Self {
        Self {
            widget,
            kind,
            lifecycle: Lifecycle::Active,
            dirty: true,
            in_dirty_list: false,
            depth,
            inherited: None,
            dependencies: HashSet::new(),
            had_unsatisfied_dependencies: false,
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        self.lifecycle == Lifecycle::Active
    }
}
