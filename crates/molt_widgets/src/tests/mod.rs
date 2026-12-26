//! Framework tests: lifecycle, reconciliation, render wiring, inherited
//! widgets, global keys, state handles and the frame pipeline.

use std::cell::RefCell;
use std::rc::Rc;

use molt_core::{BoxConstraints, Offset, Size};
use molt_render::{LayoutCtx, RenderId, RenderObject, RenderTree};

use crate::{
    BuildCx, Children, ElementId, IntoWidget, RenderMut, RenderObjectWidget, SizedBox, State, StatefulWidget,
    StatelessWidget, Widget, testing::WidgetTester,
};

mod animated_list;
mod animation;
mod custom;
mod dismissible;
mod drag_and_drop;
mod editable;
mod focus;
mod gestures;
mod global_key;
mod heroes;
mod images;
mod inherited;
mod interactive_viewer;
mod keyed;
mod lifecycle;
mod misc;
mod navigator;
mod overlay;
mod render_wiring;
mod reorderable;
mod scheduler;
mod scrolling;
mod scrolling2;
mod selection_hooks;
mod sliver_extra;
mod small_fixes;
mod state;
mod table;
mod text;
mod text_input;
mod ticker_deadlines;
mod transforms;
mod widgets;

/// A shared call log. Tests may use `Rc<RefCell<..>>`; the framework does
/// not.
pub(crate) type Log = Rc<RefCell<Vec<String>>>;

pub(crate) fn new_log() -> Log {
    Rc::new(RefCell::new(Vec::new()))
}

/// Drains the log.
pub(crate) fn take(log: &Log) -> Vec<String> {
    std::mem::take(&mut *log.borrow_mut())
}

pub(crate) fn push(log: &Log, entry: impl Into<String>) {
    log.borrow_mut().push(entry.into());
}

/// Counts entries ending in `suffix`.
pub(crate) fn count(entries: &[String], suffix: &str) -> usize {
    entries.iter().filter(|e| e.ends_with(suffix)).count()
}

// ---------------------------------------------------------------------------
// Test render objects.

/// A leaf of fixed size carrying a tag, so tests can read render order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TagBox {
    pub(crate) tag: u32,
    pub(crate) size: Size,
}

impl RenderObject for TagBox {
    fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        constraints.constrain(self.size)
    }
}

/// A different leaf type, to test render object replacement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct OtherBox {
    pub(crate) tag: u32,
}

impl RenderObject for OtherBox {
    fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        constraints.smallest()
    }
}

/// Stacks children vertically with loose constraints.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct VList;

impl RenderObject for VList {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let mut y = 0.0;
        let mut width: f64 = 0.0;
        for child in ctx.children() {
            let size = ctx.layout_child(child, constraints.loosen());
            ctx.position_child(child, Offset::new(0.0, y));
            y += size.height;
            width = width.max(size.width);
        }
        constraints.constrain(Size::new(width, y))
    }
}

// ---------------------------------------------------------------------------
// Test widgets.

/// Render widget for [`TagBox`]. Changing `tag` repaints, changing `size`
/// relayouts.
#[derive(Clone, Debug)]
pub(crate) struct Tag {
    pub(crate) tag: u32,
    pub(crate) size: Size,
}

impl Tag {
    pub(crate) fn new(tag: u32) -> Self {
        Self {
            tag,
            size: Size::new(10.0, 10.0),
        }
    }
}

impl RenderObjectWidget for Tag {
    type Render = TagBox;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> TagBox {
        TagBox {
            tag: self.tag,
            size: self.size,
        }
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, TagBox>) {
        render.layout_if(|r| r.size != self.size, |r| r.size = self.size);
        render.paint_if(|r| r.tag != self.tag, |r| r.tag = self.tag);
    }
}

/// Render widget for [`OtherBox`].
#[derive(Clone, Debug)]
pub(crate) struct Other(pub(crate) u32);

impl RenderObjectWidget for Other {
    type Render = OtherBox;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> OtherBox {
        OtherBox { tag: self.0 }
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, OtherBox>) {
        render.paint_if(|r| r.tag != self.0, |r| r.tag = self.0);
    }
}

/// Multi-child render widget for [`VList`].
#[derive(Clone, Debug, Default)]
pub(crate) struct List(pub(crate) Vec<Widget>);

impl List {
    pub(crate) fn of(children: impl IntoIterator<Item = Widget>) -> Self {
        Self(children.into_iter().collect())
    }
}

impl RenderObjectWidget for List {
    type Render = VList;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> VList {
        VList
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, _render: &mut RenderMut<'_, VList>) {}

    fn children(&self) -> Children<'_> {
        Children::Many(&self.0)
    }
}

/// A stateless wrapper that logs its builds and returns its child.
#[derive(Clone)]
pub(crate) struct Named {
    pub(crate) name: &'static str,
    pub(crate) log: Log,
    pub(crate) child: Option<Widget>,
}

impl Named {
    pub(crate) fn new(name: &'static str, log: &Log) -> Self {
        Self {
            name,
            log: log.clone(),
            child: None,
        }
    }

    pub(crate) fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

impl StatelessWidget for Named {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        push(&self.log, format!("{}:build", self.name));
        self.child
            .clone()
            .unwrap_or_else(|| SizedBox::shrink().into_widget())
    }
}

/// A stateful widget that logs every lifecycle call.
#[derive(Clone)]
pub(crate) struct Probe {
    pub(crate) name: &'static str,
    pub(crate) log: Log,
    pub(crate) child: Option<Widget>,
}

impl Probe {
    pub(crate) fn new(name: &'static str, log: &Log) -> Self {
        Self {
            name,
            log: log.clone(),
            child: None,
        }
    }

    pub(crate) fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

pub(crate) struct ProbeState {
    pub(crate) name: &'static str,
    pub(crate) log: Log,
    pub(crate) count: u32,
}

impl StatefulWidget for Probe {
    type State = ProbeState;

    fn create_state(&self) -> ProbeState {
        push(&self.log, format!("{}:create_state", self.name));
        ProbeState {
            name: self.name,
            log: self.log.clone(),
            count: 0,
        }
    }
}

impl State<Probe> for ProbeState {
    fn init_state(&mut self, _widget: &Probe, _cx: &mut BuildCx<'_>) {
        push(&self.log, format!("{}:init_state", self.name));
    }

    fn did_update_widget(&mut self, _old: &Probe, _new: &Probe) {
        push(&self.log, format!("{}:did_update_widget", self.name));
    }

    fn did_change_dependencies(&mut self, _cx: &mut BuildCx<'_>) {
        push(&self.log, format!("{}:did_change_dependencies", self.name));
    }

    fn build(&mut self, widget: &Probe, _cx: &mut BuildCx<'_>) -> Widget {
        push(&self.log, format!("{}:build", self.name));
        widget
            .child
            .clone()
            .unwrap_or_else(|| SizedBox::shrink().into_widget())
    }

    fn deactivate(&mut self) {
        push(&self.log, format!("{}:deactivate", self.name));
    }

    fn activate(&mut self) {
        push(&self.log, format!("{}:activate", self.name));
    }

    fn dispose(&mut self) {
        push(&self.log, format!("{}:dispose", self.name));
    }
}

// ---------------------------------------------------------------------------
// Helpers.

/// The tags of the render children of `parent`, in order. `OtherBox`
/// children report `1000 + tag`.
pub(crate) fn render_tags(tree: &RenderTree, parent: RenderId) -> Vec<u32> {
    tree.children(parent)
        .map(|c| {
            tree.object::<TagBox>(c)
                .map(|t| t.tag)
                .or_else(|| tree.object::<OtherBox>(c).map(|o| 1000 + o.tag))
                .unwrap_or(u32::MAX)
        })
        .collect()
}

/// The single element whose widget is a `W`.
pub(crate) fn find_one<W: 'static>(tester: &WidgetTester) -> ElementId {
    let found = tester.find_by_type::<W>();
    assert_eq!(found.len(), 1, "expected one {}", std::any::type_name::<W>());
    found[0]
}

/// Checks invariants that must hold between frames: the element tree has
/// one root, every element is active, depths match, every render node is
/// owned by exactly one render-object element, and the render parent of
/// each element's render object is the render object of its nearest
/// render-object ancestor, in element order.
pub(crate) fn assert_consistent(tester: &WidgetTester) {
    let owner = tester.owner();
    let elements = &owner.elements;
    let roots: Vec<ElementId> = elements.roots().collect();
    match owner.root() {
        Some(root) => assert_eq!(roots, vec![root], "element tree has stray roots"),
        None => assert!(roots.is_empty(), "elements left without a root"),
    }
    let mut render_owners = std::collections::HashSet::new();
    for (id, node) in elements.iter() {
        assert!(node.is_active(), "inactive element survived the build");
        assert_eq!(node.depth, elements.depth(id), "stale depth");
        if let Some(render) = node.kind.render_id() {
            assert!(
                owner.render.contains(render),
                "element points at a dead render node"
            );
            assert!(render_owners.insert(render), "render node owned twice");
        }
    }
    assert_eq!(render_owners.len(), owner.render.len(), "orphaned render nodes");
    // Render children of each render element mirror its element children.
    for (id, node) in elements.iter() {
        let Some(render) = node.kind.render_id() else {
            continue;
        };
        let expected: Vec<RenderId> = elements
            .children(id)
            .filter_map(|c| owner.render_object_of(c))
            .collect();
        let actual: Vec<RenderId> = owner.render.children(render).collect();
        assert_eq!(actual, expected, "render children out of sync with elements");
    }
    if let Some(root) = owner.root() {
        assert_eq!(
            owner.render.root(),
            owner.render_object_of(root),
            "render root mismatch"
        );
    }
}
