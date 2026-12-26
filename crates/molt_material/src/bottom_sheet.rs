//! Flutter's `BottomSheet`, `ModalBottomSheetRoute` and
//! `showModalBottomSheet`, Material 3.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, Cubic, Curve, curves};
use molt_core::{Alignment, BorderRadius, BoxConstraints, Color, EdgeInsets, Offset, Radius, Size};
use molt_widgets::{
    Align, BuildCx, CustomSingleChildLayout, DragEndDetails, DragUpdateDetails, EventCx, GestureDetector,
    GlobalKey, IntoWidget, ModalRoute, NavigatorHandle, OwnerContext, Padding, Route, RouteId,
    RouteResultCallback, RouteSettings, SafeArea, SingleChildLayoutDelegate, SizedBox, Stack, State,
    StatefulWidget, StatelessWidget, Widget,
};

use crate::material::Material;
use crate::shape::MaterialShape;
use crate::theme::Theme;

/// How long a modal bottom sheet takes to come in, Flutter's
/// `_bottomSheetEnterDuration`.
pub const BOTTOM_SHEET_ENTER_DURATION: Duration = Duration::from_millis(250);
/// How long it takes to go, Flutter's `_bottomSheetExitDuration`.
pub const BOTTOM_SHEET_EXIT_DURATION: Duration = Duration::from_millis(200);
/// Downward fling speed (pixels per second) that dismisses a dragged
/// sheet, Flutter's `_minFlingVelocity`.
pub const BOTTOM_SHEET_MIN_FLING_VELOCITY: f64 = 700.0;
/// A released sheet shown less than this much is dismissed, Flutter's
/// `_closeProgressThreshold`.
pub const BOTTOM_SHEET_CLOSE_PROGRESS_THRESHOLD: f64 = 0.5;
/// The widest a Material 3 bottom sheet gets.
pub const BOTTOM_SHEET_MAX_WIDTH: f64 = 640.0;
/// The curve of a modal sheet coming in, Flutter's
/// `_modalBottomSheetCurve` (decelerate easing).
pub const BOTTOM_SHEET_CURVE: Cubic = Cubic::new(0.0, 0.0, 0.2, 1.0);
/// The barrier behind a modal sheet: black at 54 %.
pub const BOTTOM_SHEET_BARRIER_COLOR: Color = Color::from_argb32(0x8A00_0000);
/// Size of the drag handle bar.
pub const DRAG_HANDLE_SIZE: Size = Size::new(32.0, 4.0);
/// Height of the area the drag handle sits in (and the content is pushed
/// down by), Flutter's `kMinInteractiveDimension`.
pub const DRAG_HANDLE_AREA: f64 = 48.0;

/// Overrides for bottom sheets. Flutter's `BottomSheetThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct BottomSheetThemeData {
    pub background_color: Option<Color>,
    pub elevation: Option<f64>,
    pub modal_elevation: Option<f64>,
    pub shape: Option<MaterialShape>,
    pub show_drag_handle: Option<bool>,
    pub drag_handle_color: Option<Color>,
    pub max_width: Option<f64>,
    pub modal_barrier_color: Option<Color>,
}

/// The fixed part of a bottom sheet: a Material 3 surface container low
/// panel rounded by 28 at the top, elevation 1, with an optional drag
/// handle. Flutter's `BottomSheet` without its own drag handling (the
/// modal route drags it). Put one in [`Scaffold::bottom_sheet`](crate::Scaffold)
/// for a persistent sheet.
#[derive(Clone, Debug)]
pub struct BottomSheet {
    /// The content.
    pub child: Widget,
    /// Fill; the theme's surface container low when unset.
    pub background_color: Option<Color>,
    /// Elevation; 1 when unset.
    pub elevation: Option<f64>,
    /// Shape; rounded by 28 at the top when unset.
    pub shape: Option<MaterialShape>,
    /// Whether a drag handle is shown above the content; the theme's,
    /// else no, when unset.
    pub show_drag_handle: Option<bool>,
}

impl BottomSheet {
    /// A sheet showing `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: child.into_widget(),
            background_color: None,
            elevation: None,
            shape: None,
            show_drag_handle: None,
        }
    }

    /// Sets whether the drag handle shows.
    #[must_use]
    pub fn show_drag_handle(mut self, show: bool) -> Self {
        self.show_drag_handle = Some(show);
        self
    }

    /// Sets the background color.
    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }
}

impl StatelessWidget for BottomSheet {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let bt = &theme.bottom_sheet_theme;
        let scheme = &theme.color_scheme;
        let top = Radius::circular(28.0);
        let shape =
            self.shape
                .or(bt.shape)
                .unwrap_or(MaterialShape::RoundedRectangle(BorderRadius::vertical(
                    top,
                    Radius::ZERO,
                )));
        let content = if self.show_drag_handle.or(bt.show_drag_handle).unwrap_or(false) {
            let handle = SizedBox::new(DRAG_HANDLE_AREA, DRAG_HANDLE_AREA).child(
                Align::new(Alignment::CENTER).child(
                    Material::new()
                        .color(bt.drag_handle_color.unwrap_or(scheme.on_surface_variant))
                        .shape(MaterialShape::rounded(DRAG_HANDLE_SIZE.height / 2.0))
                        .child(SizedBox::new(DRAG_HANDLE_SIZE.width, DRAG_HANDLE_SIZE.height)),
                ),
            );
            Stack::new([
                Padding::new(EdgeInsets::ltrb(0.0, DRAG_HANDLE_AREA, 0.0, 0.0))
                    .child(self.child.clone())
                    .into_widget(),
                Align::new(Alignment::TOP_CENTER)
                    .factors(None, Some(1.0))
                    .child(handle)
                    .into_widget(),
            ])
            .into_widget()
        } else {
            self.child.clone()
        };
        Material::new()
            .color(
                self.background_color
                    .or(bt.background_color)
                    .unwrap_or(scheme.surface_container_low),
            )
            .elevation(self.elevation.or(bt.elevation).unwrap_or(1.0))
            // Material 3 sheets cast no shadow (Flutter's
            // `_BottomSheetDefaultsM3.shadowColor` is transparent).
            .shadow_color(Color::TRANSPARENT)
            .shape(shape)
            .child(content)
            .into_widget()
    }
}

/// Places a modal sheet: at most 9/16 of the height (all of it when
/// scroll controlled) and 640 wide, centered, its top at
/// `height - child_height * progress + drag`. Flutter's
/// `_ModalBottomSheetLayout`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalBottomSheetLayout {
    /// How far the sheet is in, 0 to 1 (already curved).
    pub progress: f64,
    /// How far the user dragged it down, in pixels.
    pub drag: f64,
    /// Whether the sheet may take the full height.
    pub is_scroll_controlled: bool,
    /// The widest the sheet gets.
    pub max_width: f64,
}

impl SingleChildLayoutDelegate for ModalBottomSheetLayout {
    fn get_constraints_for_child(&self, constraints: BoxConstraints) -> BoxConstraints {
        let max_height = if self.is_scroll_controlled {
            constraints.max_height
        } else {
            constraints.max_height * 9.0 / 16.0
        };
        let width = constraints.max_width.min(self.max_width);
        BoxConstraints::new(width, width, 0.0, max_height)
    }

    fn get_position_for_child(&self, size: Size, child_size: Size) -> Offset {
        Offset::new(
            (size.width - child_size.width) / 2.0,
            size.height - child_size.height * self.progress + self.drag,
        )
    }

    fn should_relayout(&self, old: &Self) -> bool {
        self != old
    }
}

/// The page of a [`ModalBottomSheetRoute`]: the sheet, placed by the
/// route's animation and dragged down by the user.
#[derive(Clone)]
struct ModalSheetPage {
    route: ModalBottomSheetRoute,
}

impl fmt::Debug for ModalSheetPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModalSheetPage").finish_non_exhaustive()
    }
}

/// The state of a modal sheet page: the drag offset and its settle
/// animation.
pub struct ModalSheetState {
    drag: f64,
    settle: AnimationController,
    settle_from: f64,
    key: GlobalKey,
}

impl fmt::Debug for ModalSheetState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModalSheetState")
            .field("drag", &self.drag)
            .finish_non_exhaustive()
    }
}

impl ModalSheetState {
    /// How far the sheet is dragged down, in pixels.
    pub fn drag(&self) -> f64 {
        self.drag
    }
}

impl StatefulWidget for ModalSheetPage {
    type State = ModalSheetState;

    fn create_state(&self) -> ModalSheetState {
        ModalSheetState {
            drag: 0.0,
            settle: AnimationController::new(BOTTOM_SHEET_ENTER_DURATION),
            settle_from: 0.0,
            key: GlobalKey::new(),
        }
    }
}

/// Whether a sheet released at `velocity` (pixels per second, down
/// positive) after being dragged `drag` pixels down out of `height` is
/// dismissed. Flutter's `BottomSheet._handleDragEnd`.
pub fn bottom_sheet_should_dismiss(drag: f64, height: f64, velocity: f64) -> bool {
    if velocity > BOTTOM_SHEET_MIN_FLING_VELOCITY {
        return true;
    }
    let progress = if height > 0.0 { 1.0 - drag / height } else { 1.0 };
    progress < BOTTOM_SHEET_CLOSE_PROGRESS_THRESHOLD
}

impl State<ModalSheetPage> for ModalSheetState {
    fn on_tick(&mut self, _widget: &ModalSheetPage, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let r = self.settle.tick(elapsed);
        if r.changed {
            self.drag = self.settle_from * (1.0 - curves::EASE_OUT.transform(self.settle.value()));
            cx.mark_needs_build();
        }
        if !r.animating {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &ModalSheetPage, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let route = &widget.route;
        let data = ModalRoute::of(cx);
        let animation = data.as_ref().map_or(1.0, |d| d.animation);
        let navigator = data.as_ref().map(|d| d.navigator);
        let progress = BOTTOM_SHEET_CURVE.transform(animation);
        let mut sheet = BottomSheet::new((route.builder)(cx));
        sheet.show_drag_handle = route.show_drag_handle;
        sheet.background_color = route.background_color;
        sheet.elevation = route.elevation.or(theme.bottom_sheet_theme.modal_elevation);
        let key = self.key;
        let mut sheet = sheet.into_widget().with_key(key);
        if route.enable_drag {
            let state = cx.handle::<ModalSheetState>();
            let height_of = move |cx: &EventCx<'_>| {
                cx.owner()
                    .render_object_for(&key)
                    .and_then(|id| cx.owner().render_tree().size(id))
                    .map_or(0.0, |s| s.height)
            };
            sheet = GestureDetector::new()
                .on_vertical_drag_update(move |cx: &mut EventCx<'_>, d: &DragUpdateDetails| {
                    let delta = d.primary_delta.unwrap_or(d.delta.dy);
                    state.set_state(cx, |s| {
                        s.settle.stop();
                        s.drag = (s.drag + delta).max(0.0);
                    });
                })
                .on_vertical_drag_end(move |cx: &mut EventCx<'_>, d: &DragEndDetails| {
                    let height = height_of(cx);
                    let velocity = d.primary_velocity.unwrap_or(d.velocity.pixels_per_second.dy);
                    let drag = state.read(cx, |s| s.drag).unwrap_or(0.0);
                    if bottom_sheet_should_dismiss(drag, height, velocity) {
                        if let Some(nav) = navigator {
                            nav.pop(cx);
                        }
                    } else {
                        state.set_state(cx, |s| {
                            s.settle_from = s.drag;
                            s.settle.forward(Some(0.0));
                        });
                        state.start_ticker(cx);
                    }
                })
                .child(sheet)
                .into_widget();
        }
        let layout = CustomSingleChildLayout::new(ModalBottomSheetLayout {
            progress,
            drag: self.drag,
            is_scroll_controlled: route.is_scroll_controlled,
            max_width: theme
                .bottom_sheet_theme
                .max_width
                .unwrap_or(BOTTOM_SHEET_MAX_WIDTH),
        })
        .child(sheet);
        if route.use_safe_area {
            let mut safe = SafeArea::new(layout);
            safe.bottom = false;
            safe.into_widget()
        } else {
            layout.into_widget()
        }
    }
}

/// The route of a modal bottom sheet. Flutter's `ModalBottomSheetRoute`:
/// a 54 % black barrier that dismisses it, Escape dismissing it, the
/// sheet rising over 250 ms (200 ms back) along [`BOTTOM_SHEET_CURVE`],
/// and dragging it down to dismiss it (a fling faster than 700 px/s or a
/// release with less than half of it showing).
#[derive(Clone)]
#[allow(clippy::struct_excessive_bools, reason = "Flutter's options")]
pub struct ModalBottomSheetRoute {
    builder: Rc<dyn Fn(&mut BuildCx<'_>) -> Widget>,
    settings: RouteSettings,
    barrier_color: Option<Color>,
    is_dismissible: bool,
    enable_drag: bool,
    is_scroll_controlled: bool,
    use_safe_area: bool,
    show_drag_handle: Option<bool>,
    background_color: Option<Color>,
    elevation: Option<f64>,
}

impl fmt::Debug for ModalBottomSheetRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModalBottomSheetRoute")
            .field("settings", &self.settings)
            .field("is_scroll_controlled", &self.is_scroll_controlled)
            .finish_non_exhaustive()
    }
}

impl ModalBottomSheetRoute {
    /// A sheet route whose content `builder` builds.
    pub fn new(builder: impl Fn(&mut BuildCx<'_>) -> Widget + 'static) -> Self {
        Self {
            builder: Rc::new(builder),
            settings: RouteSettings::default(),
            barrier_color: None,
            is_dismissible: true,
            enable_drag: true,
            is_scroll_controlled: false,
            use_safe_area: false,
            show_drag_handle: None,
            background_color: None,
            elevation: None,
        }
    }

    /// Sets the settings.
    #[must_use]
    pub fn settings(mut self, settings: RouteSettings) -> Self {
        self.settings = settings;
        self
    }

    /// Sets the barrier color.
    #[must_use]
    pub fn barrier_color(mut self, color: Color) -> Self {
        self.barrier_color = Some(color);
        self
    }

    /// Sets whether tapping the barrier or Escape dismisses the sheet.
    #[must_use]
    pub fn is_dismissible(mut self, dismissible: bool) -> Self {
        self.is_dismissible = dismissible;
        self
    }

    /// Sets whether the sheet can be dragged down.
    #[must_use]
    pub fn enable_drag(mut self, enable: bool) -> Self {
        self.enable_drag = enable;
        self
    }

    /// Lets the sheet take the full height instead of 9/16.
    #[must_use]
    pub fn is_scroll_controlled(mut self, controlled: bool) -> Self {
        self.is_scroll_controlled = controlled;
        self
    }

    /// Keeps the sheet out of the top and side safe area.
    #[must_use]
    pub fn use_safe_area(mut self, use_safe_area: bool) -> Self {
        self.use_safe_area = use_safe_area;
        self
    }

    /// Sets whether the drag handle shows.
    #[must_use]
    pub fn show_drag_handle(mut self, show: bool) -> Self {
        self.show_drag_handle = Some(show);
        self
    }

    /// Sets the sheet's background color.
    #[must_use]
    pub fn background_color(mut self, color: Color) -> Self {
        self.background_color = Some(color);
        self
    }
}

impl Route for ModalBottomSheetRoute {
    fn settings(&self) -> RouteSettings {
        self.settings.clone()
    }

    fn opaque(&self) -> bool {
        false
    }

    fn transition_duration(&self) -> Duration {
        BOTTOM_SHEET_ENTER_DURATION
    }

    fn reverse_transition_duration(&self) -> Duration {
        BOTTOM_SHEET_EXIT_DURATION
    }

    fn barrier_color(&self) -> Option<Color> {
        Some(self.barrier_color.unwrap_or(BOTTOM_SHEET_BARRIER_COLOR))
    }

    fn barrier_dismissible(&self) -> bool {
        self.is_dismissible
    }

    fn barrier_label(&self) -> Option<String> {
        Some("Close".to_owned())
    }

    fn build_page(&self, _cx: &mut BuildCx<'_>) -> Widget {
        ModalSheetPage { route: self.clone() }.into_widget()
    }

    fn build_transitions(
        &self,
        _cx: &mut BuildCx<'_>,
        _animation: f64,
        _secondary: f64,
        child: Widget,
    ) -> Widget {
        child
    }
}

/// Shows a modal bottom sheet with the content `builder` builds above the
/// current route of `navigator`. Flutter's `showModalBottomSheet`; set
/// options with [`ModalBottomSheetRoute`] and push it yourself for more.
pub fn show_modal_bottom_sheet(
    cx: &mut impl OwnerContext,
    navigator: NavigatorHandle,
    builder: impl Fn(&mut BuildCx<'_>) -> Widget + 'static,
    on_result: Option<RouteResultCallback>,
) -> Option<RouteId> {
    navigator.push(cx, ModalBottomSheetRoute::new(builder), on_result)
}
