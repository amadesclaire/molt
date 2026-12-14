//! Semantics to AccessKit, headless: hand-built semantics trees and a small
//! widget tree through the app runner.

#![cfg(feature = "accesskit")]

use std::cell::Cell;
use std::rc::Rc;

use accesskit::{Action, Node, NodeId as AkNodeId, Role, Toggled, TreeUpdate};
use molt_core::{Affine, Color, Offset, Rect, Size};
use molt_render::RenderSemanticsAnnotations;
use molt_semantics::{
    ActionArgs, NodeId, SemanticsAction, SemanticsConfiguration, SemanticsElement, SemanticsFlag,
    SemanticsOwner, SemanticsProperties, SemanticsTreeBuilder, SemanticsUpdate,
};
use molt_shell::accessibility::{AccessKitTree, WINDOW_NODE, accesskit_id, semantics_action};
use molt_shell::{AppConfig, AppRunner};
use molt_widgets::{
    BuildCx, Center, Children, ColoredBox, Column, EventCx, GestureDetector, IntoWidget, RenderMut,
    RenderObjectWidget, Semantics, SizedBox, Widget,
};

/// Source keys of the hand-built tree.
const ROOT: u64 = 1;
const BUTTON: u64 = 2;
const BUTTON_TEXT: u64 = 3;
const CHECKBOX: u64 = 4;
const FIELD: u64 = 5;

/// A screen with a button (labelled by a merged text child), a checked
/// checkbox and a text field. `button_label` and `with_checkbox` vary
/// between frames.
fn screen(button_label: &str, with_checkbox: bool) -> molt_semantics::SemanticsInput {
    let mut b = SemanticsTreeBuilder::new();
    b.push(SemanticsElement::new(
        ROOT,
        Rect::from_ltwh(0.0, 0.0, 400.0, 300.0),
    ));
    b.push(
        SemanticsElement::new(BUTTON, Rect::from_ltwh(0.0, 0.0, 100.0, 40.0))
            .with_offset(Offset::new(10.0, 20.0))
            .with_config(
                SemanticsConfiguration::new()
                    .boundary()
                    .with_flag(SemanticsFlag::IsButton)
                    .with_flag(SemanticsFlag::HasEnabledState)
                    .with_flag(SemanticsFlag::IsEnabled)
                    .with_action(SemanticsAction::Tap),
            ),
    );
    b.leaf(
        SemanticsElement::new(BUTTON_TEXT, Rect::from_ltwh(0.0, 0.0, 100.0, 40.0))
            .with_config(SemanticsConfiguration::new().with_label(button_label)),
    );
    b.pop();
    if with_checkbox {
        b.leaf(
            SemanticsElement::new(CHECKBOX, Rect::from_ltwh(0.0, 0.0, 24.0, 24.0))
                .with_offset(Offset::new(10.0, 80.0))
                .with_config(
                    SemanticsConfiguration::new()
                        .boundary()
                        .with_label("Agree")
                        .with_flag(SemanticsFlag::HasCheckedState)
                        .with_flag(SemanticsFlag::IsChecked)
                        .with_action(SemanticsAction::Tap),
                ),
        );
    }
    b.leaf(
        SemanticsElement::new(FIELD, Rect::from_ltwh(0.0, 0.0, 200.0, 30.0))
            .with_offset(Offset::new(10.0, 120.0))
            .with_config(
                SemanticsConfiguration::new()
                    .boundary()
                    .with_label("Name")
                    .with_value("Ada")
                    .with_flag(SemanticsFlag::IsTextField)
                    .with_flag(SemanticsFlag::IsFocused)
                    .with_action(SemanticsAction::SetText),
            ),
    );
    b.pop();
    ok(b.finish())
}

fn flush(owner: &mut SemanticsOwner, input: &molt_semantics::SemanticsInput) -> SemanticsUpdate {
    owner.update(input);
    owner.flush()
}

fn node(update: &TreeUpdate, id: AkNodeId) -> &Node {
    match update.nodes.iter().find(|(n, _)| *n == id) {
        Some((_, node)) => node,
        None => panic!("node {id:?} not in the update"),
    }
}

fn platform_id(owner: &SemanticsOwner, key: u64) -> NodeId {
    match owner.node_by_source(key) {
        Some(node) => node.id(),
        None => panic!("no node for source {key}"),
    }
}

#[test]
fn first_update_holds_the_whole_tree() {
    let mut owner = SemanticsOwner::new();
    let update = flush(&mut owner, &screen("OK", true));
    let mut tree = AccessKitTree::new("demo", 2.0);
    let ak = tree.apply(&update);

    // The window root, then one node per semantics node; the label child
    // merged into the button.
    assert_eq!(ak.nodes.len(), 5);
    let info = ak.tree.as_ref().unwrap();
    assert_eq!(info.root, WINDOW_NODE);
    assert_eq!(info.toolkit_name.as_deref(), Some("molt"));
    let window = node(&ak, WINDOW_NODE);
    assert_eq!(window.role(), Role::Window);
    assert_eq!(window.label(), Some("demo"));
    assert_eq!(window.children(), &[accesskit_id(NodeId::ROOT)]);
    assert_eq!(
        window.transform().map(|t| t.as_coeffs()),
        Some([2.0, 0.0, 0.0, 2.0, 0.0, 0.0])
    );

    let button_id = platform_id(&owner, BUTTON);
    let checkbox_id = platform_id(&owner, CHECKBOX);
    let field_id = platform_id(&owner, FIELD);
    let root = node(&ak, accesskit_id(NodeId::ROOT));
    assert_eq!(root.role(), Role::GenericContainer);
    assert_eq!(
        root.children(),
        &[
            accesskit_id(button_id),
            accesskit_id(checkbox_id),
            accesskit_id(field_id)
        ]
    );
    assert_eq!(root.bounds(), Some(accesskit::Rect::new(0.0, 0.0, 400.0, 300.0)));

    let button = node(&ak, accesskit_id(button_id));
    assert_eq!(button.role(), Role::Button);
    assert_eq!(button.label(), Some("OK"));
    assert!(!button.is_disabled());
    assert!(button.supports_action(Action::Click));
    assert!(button.children().is_empty());
    assert_eq!(button.bounds(), Some(accesskit::Rect::new(0.0, 0.0, 100.0, 40.0)));
    assert_eq!(
        button.transform().map(|t| t.as_coeffs()),
        Some(Affine::translate(Offset::new(10.0, 20.0)).coeffs())
    );

    let checkbox = node(&ak, accesskit_id(checkbox_id));
    assert_eq!(checkbox.role(), Role::CheckBox);
    assert_eq!(checkbox.toggled(), Some(Toggled::True));
    assert_eq!(checkbox.label(), Some("Agree"));

    let field = node(&ak, accesskit_id(field_id));
    assert_eq!(field.role(), Role::TextInput);
    assert_eq!(field.value(), Some("Ada"));
    assert!(field.supports_action(Action::SetValue));
    assert_eq!(ak.focus, accesskit_id(field_id));
    assert_eq!(tree.focus(), Some(field_id));

    // The full tree matches what was sent.
    let full = tree.full_update();
    assert_eq!(full.nodes.len(), 5);
    assert_eq!(full.focus, ak.focus);
}

#[test]
fn incremental_update_and_removal() {
    let mut owner = SemanticsOwner::new();
    let mut tree = AccessKitTree::new("demo", 1.0);
    tree.apply(&flush(&mut owner, &screen("OK", true)));
    let button_id = platform_id(&owner, BUTTON);
    let checkbox_id = platform_id(&owner, CHECKBOX);
    let field_id = platform_id(&owner, FIELD);

    // Nothing changed: nothing to send.
    assert!(flush(&mut owner, &screen("OK", true)).is_empty());

    // A new label: only the button is sent, not the window root.
    let ak = tree.apply(&flush(&mut owner, &screen("Send", true)));
    assert_eq!(ak.nodes.len(), 1);
    assert!(ak.tree.is_none());
    assert_eq!(node(&ak, accesskit_id(button_id)).label(), Some("Send"));
    assert_eq!(tree.node(button_id).and_then(Node::label), Some("Send"));

    // The checkbox goes away: the root is sent with its new children, and
    // the mirror forgets the checkbox.
    let update = flush(&mut owner, &screen("Send", false));
    assert_eq!(update.removed, vec![checkbox_id]);
    let ak = tree.apply(&update);
    let root = node(&ak, accesskit_id(NodeId::ROOT));
    assert_eq!(
        root.children(),
        &[accesskit_id(button_id), accesskit_id(field_id)]
    );
    assert!(!ak.nodes.iter().any(|(id, _)| *id == accesskit_id(checkbox_id)));
    assert_eq!(tree.len(), 3);
    assert!(tree.node(checkbox_id).is_none());
    let full = tree.full_update();
    assert_eq!(full.nodes.len(), 4);

    // The window title changes: the root window node is sent again.
    tree.set_title("renamed");
    let ak = tree.apply(&SemanticsUpdate::default());
    assert_eq!(node(&ak, WINDOW_NODE).label(), Some("renamed"));
}

#[test]
fn action_requests_resolve_to_the_source() {
    let mut owner = SemanticsOwner::new();
    let mut tree = AccessKitTree::new("demo", 1.0);
    tree.apply(&flush(&mut owner, &screen("OK", true)));
    let button_id = platform_id(&owner, BUTTON);
    let request = accesskit::ActionRequest {
        action: Action::Click,
        target_tree: accesskit::TreeId::ROOT,
        target_node: accesskit_id(button_id),
        data: None,
    };
    let (node, action, args) = semantics_action(&request).unwrap();
    assert_eq!((node, action), (button_id, SemanticsAction::Tap));
    let dispatch = owner.perform_action(node, action, args).unwrap();
    assert_eq!(dispatch.source, BUTTON);
}

// ---------------------------------------------------------------------------
// Through the app runner.

/// A test widget that annotates its child, like Flutter's `Semantics`.
struct Annotated {
    properties: SemanticsProperties,
    child: Widget,
}

impl RenderObjectWidget for Annotated {
    type Render = RenderSemanticsAnnotations;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderSemanticsAnnotations {
        RenderSemanticsAnnotations::new(self.properties.clone()).with_container(true)
    }

    fn update_render_object(
        &self,
        _cx: &mut BuildCx<'_>,
        render: &mut RenderMut<'_, RenderSemanticsAnnotations>,
    ) {
        let properties = &self.properties;
        render.paint_if(
            |r| r.properties != *properties,
            |r| r.properties.clone_from(properties),
        );
    }

    fn children(&self) -> Children<'_> {
        Children::One(&self.child)
    }
}

fn button(label: &str) -> Widget {
    let mut properties = SemanticsProperties {
        button: Some(true),
        label: Some(label.to_owned()),
        ..SemanticsProperties::default()
    };
    properties.actions.insert(SemanticsAction::Tap);
    Annotated {
        properties,
        child: SizedBox::new(120.0, 40.0)
            .child(ColoredBox::new(Color::BLUE))
            .into_widget(),
    }
    .into_widget()
}

fn app(labels: &[&str]) -> Widget {
    Center::new()
        .child(Column::new(labels.iter().map(|l| button(l))))
        .into_widget()
}

fn runner(labels: &[&str]) -> AppRunner {
    let config = AppConfig {
        logical_size: Size::new(400.0, 300.0),
        scale_factor: 1.0,
        background: Color::WHITE,
    };
    ok(AppRunner::new(app(labels), config))
}

#[test]
fn semantics_cost_nothing_until_enabled() {
    let mut app = runner(&["One"]);
    app.draw_frame().unwrap();
    assert!(!app.semantics_enabled());
    assert!(app.semantics_update().is_none());
    assert!(app.semantics_owner().is_none());
    assert!(
        app.perform_semantics_action(NodeId::ROOT, SemanticsAction::Tap, ActionArgs::None)
            .is_none()
    );
}

#[test]
fn widget_tree_to_accesskit() {
    let mut app = runner(&["One", "Two"]);
    app.draw_frame().unwrap();
    app.set_semantics_enabled(true);
    let update = app.semantics_update().unwrap();
    let mut tree = AccessKitTree::new("widgets", 1.0);
    let ak = tree.apply(&update);

    let owner = app.semantics_owner().unwrap();
    let one = owner.find_by_label("One").unwrap();
    let two = owner.find_by_label("Two").unwrap();
    let one_node = node(&ak, accesskit_id(one));
    assert_eq!(one_node.role(), Role::Button);
    assert!(one_node.supports_action(Action::Click));
    assert_eq!(
        one_node.bounds(),
        Some(accesskit::Rect::new(0.0, 0.0, 120.0, 40.0))
    );
    // The column takes the full height and centers its 120 px wide
    // children horizontally in 400 px.
    let global = owner.global_rect(one).unwrap();
    assert_eq!(global, Rect::from_ltwh(140.0, 0.0, 120.0, 40.0));
    assert_eq!(owner.global_rect(two).unwrap().top, 40.0);

    // Nothing changed: no update. A rebuild with one label changed sends
    // only that button.
    app.draw_frame().unwrap();
    assert!(app.semantics_update().is_none());
    app.set_root(app_widget(&["One", "Deux"])).unwrap();
    app.draw_frame().unwrap();
    let update = app.semantics_update().unwrap();
    let ak = tree.apply(&update);
    assert_eq!(ak.nodes.len(), 1);
    assert_eq!(node(&ak, accesskit_id(two)).label(), Some("Deux"));

    // Removing a button sends its parent and forgets it.
    app.set_root(app_widget(&["One"])).unwrap();
    app.draw_frame().unwrap();
    let update = app.semantics_update().unwrap();
    assert!(update.removed.contains(&two));
    tree.apply(&update);
    assert!(tree.node(two).is_none());

    // A click from the platform resolves to the button's render object.
    let request = accesskit::ActionRequest {
        action: Action::Click,
        target_tree: accesskit::TreeId::ROOT,
        target_node: accesskit_id(one),
        data: None,
    };
    let (node_id, action, args) = semantics_action(&request).unwrap();
    let dispatch = app.perform_semantics_action(node_id, action, args).unwrap();
    assert!(
        app.owner()
            .render_tree()
            .semantics_action_target(&dispatch)
            .is_some()
    );
    assert_eq!(app.take_semantics_actions(), vec![dispatch]);

    // Turning semantics off drops the tree; on again rebuilds everything.
    app.set_semantics_enabled(false);
    assert!(app.semantics_update().is_none());
    app.set_semantics_enabled(true);
    let update = app.semantics_update().unwrap();
    assert!(update.nodes.len() >= 2);
}

/// A Material-free button: a `Semantics` button node whose tap runs
/// `on_tap`, around a `GestureDetector` with the same callback.
fn widget_button(label: &str, taps: &Rc<Cell<u32>>, via_detector: bool) -> Widget {
    let count = Rc::clone(taps);
    let tap = move |_: &mut EventCx<'_>| count.set(count.get() + 1);
    let body = SizedBox::new(120.0, 40.0).child(ColoredBox::new(Color::BLUE));
    let properties = SemanticsProperties {
        button: Some(true),
        label: Some(label.to_owned()),
        ..SemanticsProperties::default()
    };
    if via_detector {
        // The detector contributes the tap action and its callback.
        Semantics::new(properties, GestureDetector::new().on_tap(tap).child(body))
            .container(true)
            .into_widget()
    } else {
        Semantics::new(properties, body)
            .container(true)
            .on_tap(tap)
            .into_widget()
    }
}

#[test]
fn an_accesskit_click_runs_the_widget_callback() {
    let semantics_taps = Rc::new(Cell::new(0));
    let detector_taps = Rc::new(Cell::new(0));
    let root = Center::new().child(Column::new([
        widget_button("Semantics", &semantics_taps, false),
        widget_button("Detector", &detector_taps, true),
    ]));
    let config = AppConfig {
        logical_size: Size::new(400.0, 300.0),
        scale_factor: 1.0,
        background: Color::WHITE,
    };
    let mut app = ok(AppRunner::new(root, config));
    app.draw_frame().unwrap();
    app.set_semantics_enabled(true);
    let update = app.semantics_update().unwrap();
    let mut tree = AccessKitTree::new("buttons", 1.0);
    let ak = tree.apply(&update);

    for (label, taps) in [("Semantics", &semantics_taps), ("Detector", &detector_taps)] {
        let id = app.semantics_owner().unwrap().find_by_label(label).unwrap();
        let ak_node = node(&ak, accesskit_id(id));
        assert_eq!(ak_node.role(), Role::Button, "{label}");
        assert!(ak_node.supports_action(Action::Click), "{label}");

        let request = accesskit::ActionRequest {
            action: Action::Click,
            target_tree: accesskit::TreeId::ROOT,
            target_node: accesskit_id(id),
            data: None,
        };
        let (node_id, action, args) = semantics_action(&request).unwrap();
        assert_eq!(action, SemanticsAction::Tap);
        assert!(app.perform_semantics_action(node_id, action, args).is_some());
        assert_eq!(taps.get(), 1, "{label}: the callback ran once");
        // Handled by a widget: nothing left for the app to drain.
        assert!(app.take_semantics_actions().is_empty(), "{label}");
        assert!(app.needs_frame(), "{label}: a handled action asks for a frame");
        app.draw_frame().unwrap();
    }
}

fn app_widget(labels: &[&str]) -> Widget {
    app(labels)
}

/// `Ok` value or a panic, for helpers outside `#[test]` functions where
/// clippy denies `unwrap`.
fn ok<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("{error:?}"),
    }
}
