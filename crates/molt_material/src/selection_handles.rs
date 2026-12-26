//! Material text selection handles. Flutter's `MaterialTextSelectionControls`
//! handle (`_TextSelectionHandlePainter`) and the handle widgets of
//! `SelectionOverlay`.

use std::f64::consts::FRAC_PI_2;
use std::f64::consts::FRAC_PI_4;

use molt_core::{Affine, Color, Offset, Rect, Size};
use molt_paint::{Canvas, Paint, Path};
use molt_widgets::{
    CompositedTransformFollower, CustomPaint, CustomPainter, EventCx, GestureDetector, IntoWidget, LayerLink,
    SizedBox, Widget,
};

/// The diameter of a handle. Flutter's `_kHandleSize`.
pub const SELECTION_HANDLE_SIZE: f64 = 22.0;

/// The side of the square a handle can be grabbed in. Flutter pads the
/// handle to `kMinInteractiveDimension`.
pub const SELECTION_HANDLE_HIT_SIZE: f64 = 48.0;

/// Which end of the selection a handle marks. Flutter's
/// `TextSelectionHandleType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionHandleType {
    /// The start of a left-to-right selection: the pointed corner is at the
    /// top right.
    Left,
    /// The end of a left-to-right selection: the pointed corner is at the
    /// top left.
    Right,
    /// A caret: the pointed corner is on top.
    Collapsed,
}

impl SelectionHandleType {
    /// The point of the handle's painted box that sits on the selection
    /// endpoint. Flutter's `getHandleAnchor` for Material.
    pub fn anchor(self) -> Offset {
        match self {
            Self::Left => Offset::new(SELECTION_HANDLE_SIZE, 0.0),
            Self::Right => Offset::ZERO,
            Self::Collapsed => Offset::new(SELECTION_HANDLE_SIZE / 2.0, -4.0),
        }
    }

    /// The painted box of a handle whose anchor is at `endpoint`.
    pub fn rect_at(self, endpoint: Offset) -> Rect {
        Rect::from_origin_size(
            endpoint - self.anchor(),
            Size::new(SELECTION_HANDLE_SIZE, SELECTION_HANDLE_SIZE),
        )
    }
}

/// Paints one handle: a circle with one square corner. Flutter's
/// `_TextSelectionHandlePainter`, rotated per handle type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionHandlePainter {
    /// Fill color.
    pub color: Color,
    /// Which handle.
    pub kind: SelectionHandleType,
}

impl SelectionHandlePainter {
    /// The handle's outline in a `SELECTION_HANDLE_SIZE` box.
    pub fn path(kind: SelectionHandleType) -> Path {
        let r = SELECTION_HANDLE_SIZE / 2.0;
        let mut path = Path::new();
        path.add_oval(Rect::from_ltrb(
            0.0,
            0.0,
            SELECTION_HANDLE_SIZE,
            SELECTION_HANDLE_SIZE,
        ));
        path.add_rect(Rect::from_ltrb(0.0, 0.0, r, r));
        let angle = match kind {
            SelectionHandleType::Left => FRAC_PI_2,
            SelectionHandleType::Right => 0.0,
            SelectionHandleType::Collapsed => FRAC_PI_4,
        };
        if angle == 0.0 {
            return path;
        }
        let center = Offset::new(r, r);
        let rotate = Affine::translate(center) * Affine::rotate(angle) * Affine::translate(-center);
        path.transform(&rotate)
    }
}

impl CustomPainter for SelectionHandlePainter {
    fn paint(&self, canvas: &mut Canvas, _size: Size) {
        canvas.draw_path(&Self::path(self.kind), &Paint::fill(self.color));
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}

/// A draggable handle that follows `link` (a target at the selection
/// endpoint). The 48 by 48 grab area is centered on the painted handle.
pub(crate) fn selection_handle(
    link: LayerLink,
    kind: SelectionHandleType,
    color: Color,
    on_start: impl Fn(&mut EventCx<'_>, Offset) + 'static,
    on_update: impl Fn(&mut EventCx<'_>, Offset) + 'static,
    on_end: impl Fn(&mut EventCx<'_>) + 'static,
) -> Widget {
    let pad = (SELECTION_HANDLE_HIT_SIZE - SELECTION_HANDLE_SIZE) / 2.0;
    let painted = SizedBox::new(SELECTION_HANDLE_SIZE, SELECTION_HANDLE_SIZE).child(
        CustomPaint::new(SelectionHandlePainter { color, kind })
            .size(Size::new(SELECTION_HANDLE_SIZE, SELECTION_HANDLE_SIZE)),
    );
    let grab = SizedBox::new(SELECTION_HANDLE_HIT_SIZE, SELECTION_HANDLE_HIT_SIZE)
        .child(molt_widgets::Padding::new(molt_core::EdgeInsets::all(pad)).child(painted));
    let detector = GestureDetector::new()
        .behavior(molt_widgets::HitTestBehavior::Opaque)
        .on_pan_start(move |cx, d| on_start(cx, d.global_position))
        .on_pan_update(move |cx, d| on_update(cx, d.global_position))
        .on_pan_end(move |cx, _| on_end(cx))
        .child(grab);
    CompositedTransformFollower::new(link)
        .show_when_unlinked(false)
        .offset(-(kind.anchor() + Offset::new(pad, pad)))
        .child(detector)
        .into_widget()
}
