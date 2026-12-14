//! Hooks of an [`EditableText`] for a design layer's text field: the
//! clipboard and select-all entry points, the selection endpoints in global
//! coordinates, bringing a position into view, the selection handle drag
//! entry points and the handle [`LayerLink`]s, mouse wheel scrolling inside
//! a multiline field, and the context menu request.
//!
//! Everything is reached through the field's [`StateHandle`]: get it with
//! [`EditableTextState::handle_of`] from a [`GlobalKey`] on the
//! [`EditableText`], or with `StateHandle::new(element)`.
//!
//! The handle links are Flutter's `startHandleLayerLink` and
//! `endHandleLayerLink`: the field puts a zero size
//! [`CompositedTransformTarget`] at the start and at the end point of its
//! selection (the bottom of the line, in the field's coordinates, scroll
//! included; both at the caret when collapsed). A handle drawn in an
//! overlay with a [`CompositedTransformFollower`](crate::CompositedTransformFollower)
//! on the link follows the selection, the field's scrolling and any
//! transform above it. The points are read after each layout and the field
//! rebuilds when they moved.

use molt_core::{Offset, StackFit};
use molt_gestures::{PointerEvent, PointerEventKind};
use molt_text::{RenderEditable, TextPosition, TextSelection, TextSelectionPoint};

use crate::composited::{CompositedTransformTarget, LayerLink};
use crate::context::{EventCx, OwnerContext, StateHandle, owner_of};
use crate::editable_text::{EditableText, EditableTextState, SelectionChangedCause, edit, field_ref};
use crate::element::ElementId;
use crate::key::GlobalKey;
use crate::owner::BuildOwner;
use crate::widget::{IntoWidget, Widget};
use crate::{Positioned, SizedBox, Stack};

/// The two handle links of a field (each [`LayerLink::default`] is a new
/// link).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct HandleLinks {
    pub(crate) start: LayerLink,
    pub(crate) end: LayerLink,
    /// The start and end points the targets were last built at, in the
    /// render object's coordinates.
    pub(crate) points: Option<(Offset, Offset)>,
}

/// Wraps the field's render object widget in a pass-through stack holding
/// the two handle targets at their last known points.
pub(crate) fn with_handle_targets(links: &HandleLinks, leaf: Widget) -> Widget {
    let (start, end) = links.points.unwrap_or((Offset::ZERO, Offset::ZERO));
    let target = |link: LayerLink, at: Offset| {
        Positioned::new(CompositedTransformTarget::new(link).child(SizedBox::shrink()))
            .left(at.dx)
            .top(at.dy)
            .into_widget()
    };
    Stack::new([leaf, target(links.start, start), target(links.end, end)])
        .fit(StackFit::Passthrough)
        .into_widget()
}

/// The bottom left corner of a caret rect.
trait BottomLeft {
    fn bottom_left_point(self) -> Offset;
}

impl BottomLeft for molt_core::Rect {
    fn bottom_left_point(self) -> Offset {
        Offset::new(self.left, self.bottom)
    }
}

/// The start and end points of `selection` in the render object's
/// coordinates (the same point twice for a caret).
fn endpoints(render: &RenderEditable, selection: TextSelection) -> (Offset, Offset) {
    let selection = selection.clamped(&render.config().text);
    let points = render.endpoints_for_selection(selection);
    let first = points.first().map_or_else(
        || {
            render
                .caret_rect_for(selection.extent_position())
                .bottom_left_point()
        },
        |p| p.point,
    );
    let last = points.last().map_or(first, |p| p.point);
    (first, last)
}

/// The after-layout hook of a field: moves the handle targets to the
/// selection's endpoints, rebuilding the field when they moved.
pub(crate) fn update_handle_points(owner: &mut BuildOwner, element: ElementId) -> bool {
    let handle = StateHandle::<EditableTextState>::new(element);
    let Some(field) = field_ref(owner, handle) else {
        return false;
    };
    let Some(id) = field.render else {
        return false;
    };
    let selection = field.controller.selection(owner);
    let Some(points) = owner
        .render
        .object::<RenderEditable>(id)
        .map(|r| endpoints(r, selection))
    else {
        return false;
    };
    let changed = owner
        .with_state_mut::<EditableTextState, _>(element, |s| {
            let changed = s.handle_links.points != Some(points);
            s.handle_links.points = Some(points);
            changed
        })
        .unwrap_or(false);
    if changed {
        owner.mark_needs_build(element);
    }
    changed
}

impl EditableTextState {
    /// The handle of the field whose [`EditableText`] carries `key`.
    pub fn handle_of(cx: &impl OwnerContext, key: &GlobalKey) -> Option<StateHandle<Self>> {
        let owner = owner_of(cx);
        let element = owner.element_for(key)?;
        let handle = StateHandle::<Self>::new(element);
        handle.is_mounted(cx).then_some(handle)
    }
}

/// The text position under a global point, through every transform above
/// the field (composited followers included).
fn position_at_global(
    owner: &BuildOwner,
    handle: StateHandle<EditableTextState>,
    global: Offset,
) -> Option<TextPosition> {
    let id = field_ref(owner, handle)?.render?;
    let tree = &owner.render;
    let local = tree.global_to_local(id, global)?;
    tree.object::<RenderEditable>(id)
        .map(|r| r.position_for_point(local))
}

impl StateHandle<EditableTextState> {
    /// Copies the selection to the clipboard, Flutter's
    /// `copySelection`. Does nothing for a caret or an obscured field.
    pub fn copy_selection(self, cx: &mut EventCx<'_>) {
        crate::text_editing_intents::copy_selection(cx, self, false);
    }

    /// Cuts the selection to the clipboard, Flutter's `cutSelection`.
    /// Refused when obscured or read only.
    pub fn cut_selection(self, cx: &mut EventCx<'_>) {
        crate::text_editing_intents::copy_selection(cx, self, true);
    }

    /// Replaces the selection with the clipboard's text, Flutter's
    /// `pasteText`. Refused when read only.
    pub fn paste(self, cx: &mut EventCx<'_>) {
        crate::text_editing_intents::paste(cx, self);
    }

    /// Selects all the text, Flutter's `selectAll`.
    pub fn select_all(self, cx: &mut EventCx<'_>, cause: SelectionChangedCause) {
        edit(cx, self, Some(cause), false, |e| e.editor.select_all());
    }

    /// Sets the selection as the user would (`on_selection_changed` runs
    /// with `cause`), Flutter's `userUpdateTextEditingValue` for a
    /// selection. Returns whether it changed.
    pub fn set_selection(
        self,
        cx: &mut EventCx<'_>,
        selection: TextSelection,
        cause: SelectionChangedCause,
    ) -> bool {
        edit(cx, self, Some(cause), false, |e| {
            e.editor.set_selection(selection);
        })
    }

    /// The cause of the last selection change made through the field
    /// (`None` before any, or when the input method made it).
    pub fn selection_changed_cause(self, cx: &impl OwnerContext) -> Option<SelectionChangedCause> {
        self.read(cx, |s| s.last_cause).flatten()
    }

    /// The endpoints of the controller's selection in global coordinates:
    /// one point (the caret's bottom) when collapsed, else the start and
    /// the end, each at the bottom of its line with the text direction
    /// there. Flutter's `RenderEditable.getEndpointsForSelection` mapped to
    /// global coordinates. Empty before the first layout.
    pub fn selection_endpoints(self, cx: &impl OwnerContext) -> Vec<TextSelectionPoint> {
        let owner = owner_of(cx);
        let Some(field) = field_ref(owner, self) else {
            return Vec::new();
        };
        let Some(id) = field.render else {
            return Vec::new();
        };
        let tree = &owner.render;
        let Some(render) = tree.object::<RenderEditable>(id) else {
            return Vec::new();
        };
        let selection = field.controller.selection(owner).clamped(&render.config().text);
        let mut points = render.endpoints_for_selection(selection);
        if points.is_empty() {
            points.push(TextSelectionPoint {
                point: render
                    .caret_rect_for(selection.extent_position())
                    .bottom_left_point(),
                direction: None,
            });
        }
        for p in &mut points {
            p.point = tree.local_to_global(id, p.point);
        }
        points
    }

    /// Scrolls the field's own text so the caret rect of `position` is
    /// visible, Flutter's `bringIntoView` (enclosing scrollables are not
    /// moved). Takes effect at once, without a frame.
    pub fn bring_into_view(self, cx: &mut impl OwnerContext, position: TextPosition) {
        let owner = crate::context::owner_of_mut(cx);
        let Some(id) = field_ref(owner, self).and_then(|f| f.render) else {
            return;
        };
        let target = owner
            .render
            .object::<RenderEditable>(id)
            .map(|r| r.scroll_offset_to_reveal(r.caret_rect_for(position)));
        if let Some(target) = target {
            RenderEditable::set_scroll_offset_in(&mut owner.render, id, target);
        }
    }

    /// Moves the selection's base to the text position under `global`,
    /// keeping the extent: a selection handle drag. The cause is
    /// [`SelectionChangedCause::Drag`]. Returns whether the selection
    /// changed.
    pub fn move_selection_base_to(self, cx: &mut EventCx<'_>, global: Offset) -> bool {
        self.move_selection_end_to(cx, global, true)
    }

    /// Moves the selection's extent to the text position under `global`,
    /// keeping the base: a selection handle drag. The cause is
    /// [`SelectionChangedCause::Drag`]. Returns whether the selection
    /// changed.
    pub fn move_selection_extent_to(self, cx: &mut EventCx<'_>, global: Offset) -> bool {
        self.move_selection_end_to(cx, global, false)
    }

    fn move_selection_end_to(self, cx: &mut EventCx<'_>, global: Offset, base: bool) -> bool {
        let Some(position) = position_at_global(cx.owner(), self, global) else {
            return false;
        };
        let changed = edit(cx, self, Some(SelectionChangedCause::Drag), false, |e| {
            let current = e.editor.value.selection;
            let next = if base {
                TextSelection::new(position.offset, current.extent)
            } else {
                TextSelection::new(current.base, position.offset).with_affinity(position.affinity)
            };
            e.editor.set_selection(next);
        });
        if let Some(id) = field_ref(cx.owner(), self).and_then(|f| f.render) {
            // Follow the dragged end, as Flutter's handle drag does.
            let target = cx
                .owner()
                .render
                .object::<RenderEditable>(id)
                .map(|r| r.scroll_offset_to_reveal(r.caret_rect_for(position)));
            if let Some(target) = target {
                RenderEditable::set_scroll_offset_in(&mut cx.owner_mut().render, id, target);
            }
        }
        changed
    }

    /// The link of the target at the selection's start point (the caret
    /// when collapsed), Flutter's `startHandleLayerLink`.
    pub fn start_handle_layer_link(self, cx: &impl OwnerContext) -> Option<LayerLink> {
        self.read(cx, |s| s.handle_links.start)
    }

    /// The link of the target at the selection's end point (the caret when
    /// collapsed), Flutter's `endHandleLayerLink`.
    pub fn end_handle_layer_link(self, cx: &impl OwnerContext) -> Option<LayerLink> {
        self.read(cx, |s| s.handle_links.end)
    }
}

/// Mouse wheel over a multiline field: scrolls its text by the wheel delta
/// while it can move, claiming the signal so enclosing scrollables keep
/// still; at either end the signal goes on to them.
pub(crate) fn wheel_scroll(
    cx: &mut EventCx<'_>,
    handle: StateHandle<EditableTextState>,
    event: &PointerEvent,
) {
    let PointerEventKind::Scroll { scroll_delta } = event.kind else {
        return;
    };
    let owner = cx.owner_mut();
    let Some(field) = field_ref(owner, handle) else {
        return;
    };
    if !field.widget.is_multiline() {
        return;
    }
    let Some(id) = field.render else {
        return;
    };
    let delta = scroll_delta.dy;
    let Some(target) = owner.render.object::<RenderEditable>(id).and_then(|r| {
        let current = r.effective_scroll_offset();
        let target = (current + delta).clamp(0.0, r.max_scroll_extent().max(0.0));
        (delta.is_finite() && target != current).then_some(target)
    }) else {
        return;
    };
    if owner.claim_pointer_signal() {
        RenderEditable::set_scroll_offset_in(&mut owner.render, id, target);
    }
}

/// Reports a context menu request at `global` to the field's
/// `on_context_menu_request`.
pub(crate) fn request_context_menu(
    cx: &mut EventCx<'_>,
    handle: StateHandle<EditableTextState>,
    global: Offset,
) {
    let callback = field_ref(cx.owner(), handle).and_then(|f| f.widget.on_context_menu_request.clone());
    if let Some(callback) = callback {
        callback(cx, global);
    }
}

/// A secondary mouse click: moves the caret to the click unless it lands
/// inside the selection (Flutter's `onSecondaryTapDown` on desktop), then
/// requests the context menu there.
pub(crate) fn secondary_click(cx: &mut EventCx<'_>, handle: StateHandle<EditableTextState>, global: Offset) {
    let Some(field) = field_ref(cx.owner(), handle) else {
        return;
    };
    if field.widget.on_context_menu_request.is_none() {
        return;
    }
    if let Some(focus) = field.focus
        && !focus.has_focus(cx)
    {
        focus.request_focus(cx);
    }
    if field.widget.enable_interactive_selection
        && let Some(position) = position_at_global(cx.owner(), handle, global)
    {
        let selection = field.controller.selection(cx);
        let inside = !selection.is_collapsed()
            && position.offset >= selection.start()
            && position.offset <= selection.end();
        if !inside {
            edit(cx, handle, Some(SelectionChangedCause::Tap), false, |e| {
                e.editor.set_selection(TextSelection::from_position(position));
            });
        }
    }
    request_context_menu(cx, handle, global);
}

impl EditableText {
    /// Sets [`on_context_menu_request`](Self::on_context_menu_request).
    pub fn on_context_menu_request(mut self, f: impl Fn(&mut EventCx<'_>, Offset) + 'static) -> Self {
        self.on_context_menu_request = Some(std::rc::Rc::new(f));
        self
    }
}
