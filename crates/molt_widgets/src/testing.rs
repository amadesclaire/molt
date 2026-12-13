//! A headless harness for widget tests, like Flutter's `WidgetTester`.

use std::sync::Arc;

use molt_core::{BoxConstraints, Offset, Rect, Size};
use molt_paint::DisplayList;
use molt_render::RenderId;

use crate::context::StateHandle;
use crate::element::ElementId;
use crate::error::FrameError;
use crate::key::Key;
use crate::owner::{BuildOwner, FrameOutput};
use crate::widget::IntoWidget;

/// Pumps widgets through build, layout and paint without a window or GPU.
#[derive(Debug)]
pub struct WidgetTester {
    owner: BuildOwner,
    constraints: BoxConstraints,
    last: Option<FrameOutput>,
}

impl Default for WidgetTester {
    fn default() -> Self {
        Self::new()
    }
}

impl WidgetTester {
    /// A tester with a tight 800 x 600 surface, Flutter's default test size.
    pub fn new() -> Self {
        Self::with_size(Size::new(800.0, 600.0))
    }

    /// A tester with a tight surface of `size`.
    pub fn with_size(size: Size) -> Self {
        Self::with_constraints(BoxConstraints::tight(size))
    }

    /// A tester that lays the root out with `constraints`.
    pub fn with_constraints(constraints: BoxConstraints) -> Self {
        Self {
            owner: BuildOwner::new(),
            constraints,
            last: None,
        }
    }

    /// Changes the root constraints for the following frames.
    pub fn set_constraints(&mut self, constraints: BoxConstraints) {
        self.constraints = constraints;
    }

    /// Sets `widget` as the root and runs a frame.
    ///
    /// # Errors
    ///
    /// The first error of the build or the frame. The tester stays usable.
    pub fn pump_widget<M>(&mut self, widget: impl IntoWidget<M>) -> Result<FrameOutput, FrameError> {
        let built = self.owner.set_root(widget);
        let frame = self.pump();
        built?;
        frame
    }

    /// Runs a frame: rebuilds dirty elements, lays out and paints.
    ///
    /// # Errors
    ///
    /// The first error of the frame. The tester stays usable.
    pub fn pump(&mut self) -> Result<FrameOutput, FrameError> {
        let frame = self.owner.pump(self.constraints);
        if let Ok(output) = &frame {
            self.last = Some(output.clone());
        }
        frame
    }

    /// Every element whose widget is a `W`, in depth-first pre-order.
    pub fn find_by_type<W: 'static>(&self) -> Vec<ElementId> {
        self.find(|owner, e| owner.widget(e).is_some_and(crate::Widget::is::<W>))
    }

    /// Every element whose widget carries `key`, in depth-first pre-order.
    pub fn find_by_key(&self, key: &Key) -> Vec<ElementId> {
        self.find(|owner, e| owner.widget(e).and_then(|w| w.key()) == Some(key))
    }

    fn find(&self, matches: impl Fn(&BuildOwner, ElementId) -> bool) -> Vec<ElementId> {
        let Some(root) = self.owner.root() else {
            return Vec::new();
        };
        self.owner
            .descendants(root)
            .into_iter()
            .filter(|&e| matches(&self.owner, e))
            .collect()
    }

    /// The render object of `element` (its own, or the nearest below it).
    pub fn render_id(&self, element: ElementId) -> Option<RenderId> {
        self.owner.render_object_of(element)
    }

    /// The laid out size of `element`'s render object.
    pub fn size(&self, element: ElementId) -> Option<Size> {
        self.owner.render_tree().size(self.render_id(element)?)
    }

    /// The rectangle of `element`'s render object in root coordinates, as
    /// the sum of the offsets up the render tree. Paint transforms are not
    /// applied.
    pub fn rect(&self, element: ElementId) -> Option<Rect> {
        let tree = self.owner.render_tree();
        let id = self.render_id(element)?;
        let size = tree.size(id)?;
        let mut origin = Offset::ZERO;
        let mut current = Some(id);
        while let Some(node) = current {
            origin += tree.offset(node)?;
            current = tree.parent(node);
        }
        Some(Rect::from_origin_size(origin, size))
    }

    /// Runs `f` on the state of `element` if it is an `S`.
    pub fn state<S: 'static, R>(&self, element: ElementId, f: impl FnOnce(&S) -> R) -> Option<R> {
        StateHandle::<S>::new(element).read(&self.owner, f)
    }

    /// Taps at `position` (root coordinates): hit tests and calls the
    /// `on_tap` of every hit listener. Returns how many ran. Call
    /// [`pump`](Self::pump) to see the effect.
    pub fn tap_at(&mut self, position: Offset) -> usize {
        self.owner.dispatch_tap(position)
    }

    /// Taps at the center of `element`'s render object.
    pub fn tap(&mut self, element: ElementId) -> usize {
        match self.rect(element) {
            Some(rect) => self.tap_at(rect.center()),
            None => 0,
        }
    }

    /// The display list of the last successful frame.
    pub fn display_list(&self) -> Option<Arc<DisplayList>> {
        self.last.as_ref().map(|f| Arc::clone(&f.display_list))
    }

    /// The owner.
    pub fn owner(&self) -> &BuildOwner {
        &self.owner
    }

    /// The owner, mutably.
    pub fn owner_mut(&mut self) -> &mut BuildOwner {
        &mut self.owner
    }
}
