//! Frame timing, for a future performance overlay.

use std::time::Duration;

/// How long the phases of the last frame took, measured with
/// [`std::time::Instant`].
///
/// [`AppRunner::draw_frame`](crate::AppRunner::draw_frame) fills `build`
/// through `encode`; the binding that renders the scene fills `render`
/// with [`AppRunner::record_render_time`](crate::AppRunner::record_render_time).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameStats {
    /// Which frame this is: the [`AppRunner::frame_count`](crate::AppRunner::frame_count)
    /// after it was drawn.
    pub frame: u64,
    /// Ticking tickers and rebuilding dirty widgets.
    pub build: Duration,
    /// Laying out the render tree.
    pub layout: Duration,
    /// Painting the render tree into a display list.
    pub paint: Duration,
    /// Encoding the display list into a vello scene. Zero for an unchanged
    /// frame.
    pub encode: Duration,
    /// Rendering the scene on the GPU and presenting it, as reported by
    /// the binding. Zero until reported.
    pub render: Duration,
    /// Updating the semantics tree, when accessibility is on.
    pub semantics: Duration,
}

impl FrameStats {
    /// The sum of every phase.
    pub fn total(&self) -> Duration {
        self.build + self.layout + self.paint + self.encode + self.render + self.semantics
    }
}
