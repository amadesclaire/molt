//! A headless harness for widget tests, like Flutter's `WidgetTester`.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use molt_core::{BoxConstraints, Offset, Rect, Size};
use molt_paint::DisplayList;
use molt_render::RenderId;
use molt_text::FontCollection;

use crate::context::StateHandle;
use crate::element::ElementId;
use crate::error::FrameError;
use crate::key::Key;
use crate::owner::{BuildOwner, FrameOutput};
use crate::widget::IntoWidget;

/// The frame step [`WidgetTester::pump_and_settle`] uses: one frame at
/// 60 Hz, rounded down to whole milliseconds as in Flutter's tests.
pub const SETTLE_STEP: Duration = Duration::from_millis(16);

/// The most frames [`WidgetTester::pump_and_settle`] pumps before giving up:
/// ten minutes of [`SETTLE_STEP`] frames, Flutter's default timeout.
pub const SETTLE_MAX_FRAMES: usize = 37_500;

/// Why [`WidgetTester::pump_and_settle`] failed.
#[derive(Clone, Debug, PartialEq)]
pub enum SettleError {
    /// A frame failed.
    Frame(FrameError),
    /// Tickers were still active after this many frames.
    Timeout {
        /// Frames pumped before giving up.
        frames: usize,
    },
}

impl fmt::Display for SettleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame(e) => write!(f, "frame failed while settling: {e}"),
            Self::Timeout { frames } => {
                write!(f, "tickers still active after {frames} frames")
            }
        }
    }
}

impl std::error::Error for SettleError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Frame(e) => Some(e),
            Self::Timeout { .. } => None,
        }
    }
}

impl From<FrameError> for SettleError {
    fn from(e: FrameError) -> Self {
        Self::Frame(e)
    }
}

/// Pumps widgets through build, layout and paint without a window or GPU.
///
/// The tester keeps a fake clock for animations. [`pump`](Self::pump) runs
/// [`BuildOwner::begin_frame`] at the current time and then a frame;
/// [`pump_duration`](Self::pump_duration) moves the clock first. The
/// render tree holds the bundled test fonts
/// ([`FontCollection::with_test_fonts`]) as its font service, so text
/// widgets lay out with real metrics.
#[derive(Debug)]
pub struct WidgetTester {
    owner: BuildOwner,
    constraints: BoxConstraints,
    last: Option<FrameOutput>,
    clock: Duration,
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
        let mut owner = BuildOwner::new();
        owner.insert_service(FontCollection::with_test_fonts());
        Self {
            owner,
            constraints,
            last: None,
            clock: Duration::ZERO,
        }
    }

    /// Changes the root constraints for the following frames.
    pub fn set_constraints(&mut self, constraints: BoxConstraints) {
        self.constraints = constraints;
    }

    /// Runs a frame that sets `widget` as the root: ticks active tickers at
    /// the current fake time, mounts or updates the root, lays out and
    /// paints.
    ///
    /// # Errors
    ///
    /// The first error of the build or the frame. The tester stays usable.
    pub fn pump_widget<M>(&mut self, widget: impl IntoWidget<M>) -> Result<FrameOutput, FrameError> {
        // Flutter's order: the frame's tickers run first, then the build
        // that mounts the new widget. A ticker started by that build gets
        // its first tick at the next frame.
        self.owner.begin_frame(self.clock);
        let built = self.owner.set_root(widget);
        let frame = self.frame();
        built?;
        frame
    }

    /// Runs a frame at the current fake time: ticks active tickers
    /// ([`BuildOwner::begin_frame`]), rebuilds dirty elements, lays out and
    /// paints. Like Flutter's `pump()` with no duration.
    ///
    /// # Errors
    ///
    /// The first error of the frame. The tester stays usable.
    pub fn pump(&mut self) -> Result<FrameOutput, FrameError> {
        self.owner.begin_frame(self.clock);
        self.frame()
    }

    /// Build, layout and paint, without ticking.
    fn frame(&mut self) -> Result<FrameOutput, FrameError> {
        let frame = self.owner.pump(self.constraints);
        if let Ok(output) = &frame {
            self.last = Some(output.clone());
        }
        frame
    }

    /// Moves the fake clock forward by `duration`, then runs a frame. Like
    /// Flutter's `pump(duration)`.
    ///
    /// # Errors
    ///
    /// The first error of the frame. The tester stays usable.
    pub fn pump_duration(&mut self, duration: Duration) -> Result<FrameOutput, FrameError> {
        self.clock += duration;
        self.pump()
    }

    /// Pumps [`SETTLE_STEP`] frames until no ticker is active and nothing
    /// needs a rebuild, at least one frame. Returns the number of frames
    /// pumped. Like Flutter's `pumpAndSettle`.
    ///
    /// # Errors
    ///
    /// [`SettleError::Frame`] for the first failed frame, and
    /// [`SettleError::Timeout`] when tickers are still active after
    /// [`SETTLE_MAX_FRAMES`] frames (a repeating animation never settles).
    pub fn pump_and_settle(&mut self) -> Result<usize, SettleError> {
        self.pump_and_settle_with(SETTLE_STEP, SETTLE_MAX_FRAMES)
    }

    /// [`pump_and_settle`](Self::pump_and_settle) with a custom frame step
    /// and frame limit.
    ///
    /// # Errors
    ///
    /// As for `pump_and_settle`, with `max_frames` as the limit.
    pub fn pump_and_settle_with(&mut self, step: Duration, max_frames: usize) -> Result<usize, SettleError> {
        let mut frames = 0;
        loop {
            if frames >= max_frames {
                return Err(SettleError::Timeout { frames });
            }
            self.pump_duration(step)?;
            frames += 1;
            if !self.owner.has_active_tickers() && !self.owner.needs_build() {
                return Ok(frames);
            }
        }
    }

    /// The fake clock: the timestamp the next [`pump`](Self::pump) passes to
    /// [`BuildOwner::begin_frame`].
    pub fn now(&self) -> Duration {
        self.clock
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
