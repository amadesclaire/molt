//! The reactive widget layer of molt: Flutter's widget, element and state
//! architecture on top of [`molt_render`].
//!
//! Three trees, as in Flutter:
//!
//! - [`Widget`]s are immutable descriptions, shared behind `Rc` and thrown
//!   away on every rebuild.
//! - Elements are the long-lived instances, stored in an arena
//!   ([`molt_core::tree::Tree`]) owned by the [`BuildOwner`] and addressed
//!   by [`ElementId`]. Stateful elements own their [`State`].
//! - Render objects live in the owner's [`RenderTree`](molt_render::RenderTree).
//!
//! A frame is [`BuildOwner::pump`]: rebuild dirty elements, lay out, paint.
//! [`testing::WidgetTester`] wraps that for tests.
//!
//! State changes go through a typed, copyable [`StateHandle`], usable from
//! event callbacks through an [`EventCx`]. Nothing uses shared mutable
//! cells: during a user call the state is taken out of its element node and
//! put back afterwards.
//!
//! Animations: a state owns its `molt_animation::AnimationController` as a
//! plain field and drives it from [`State::on_tick`] while its ticker runs
//! ([`BuildCx::start_ticker`]). A shell calls [`BuildOwner::begin_frame`]
//! before each [`BuildOwner::pump`] and keeps scheduling frames while
//! [`BuildOwner::has_active_tickers`], or sleeps until
//! [`BuildOwner::next_ticker_deadline`] when every running ticker only
//! needs a frame at a known time (the caret blink does this,
//! [`State::next_tick_after`]). [`ImplicitlyAnimatedWidget`],
//! [`TweenAnimationBuilder`] and the `Animated*` widgets build on that; the
//! `*Transition` widgets show a value the parent passes in.
//!
//! Text: [`Text`] and [`RichText`] lay out with the render tree's
//! `molt_text::FontCollection` service ([`BuildOwner::insert_service`]),
//! styled through [`DefaultTextStyle`] and [`Directionality`].

mod actions;
mod animated;
mod animated_list;
mod animated_size;
pub mod async_work;
mod basic;
mod builder;
mod clipboard;
mod composited;
mod context;
mod custom;
mod dismissible;
mod drag_target;
mod editable_text;
mod editable_text_hooks;
mod element;
mod error;
mod extra;
mod focus;
mod focus_widgets;
mod geometry;
mod gesture_detector;
mod heroes;
mod hooks;
pub mod image;
mod input;
mod interactive_viewer;
mod keep_alive;
mod key;
mod keyboard;
mod layout_builder;
mod listener;
mod media_query;
mod navigator;
mod notification;
mod overlay;
mod owner;
mod page_view;
mod pages;
mod platform;
mod reorderable_list;
mod routes;
mod safe_area;
mod scheduler;
mod scroll_view;
mod scrollable;
mod scrollbar;
mod selectable_text;
mod semantics;
mod sliver;
mod sliver_header;
mod table;
pub mod testing;
mod text;
mod text_editing_controller;
mod text_editing_intents;
mod text_input;
mod text_selection;
mod ticker;
mod transitions;
mod traversal;
mod viewport;
mod widget;

#[cfg(test)]
mod tests;

pub use actions::{
    Action, ActionBinding, Actions, ActivateIntent, AnyIntent, CallbackAction, CallbackShortcuts,
    CharacterActivator, DefaultKeyboardActions, DirectionalFocusIntent, DismissIntent, DoNothingIntent,
    FocusableActionDetector, Intent, NextFocusIntent, PreviousFocusIntent, RequestFocusIntent,
    ScrollIncrementType, ScrollIntent, ShortcutActivator, Shortcuts, SingleActivator,
};
pub use animated::{
    AlignValues, AnimatedAlign, AnimatedContainer, AnimatedOpacity, AnimatedPadding, AnimatedPositioned,
    AnimatedRotation, AnimatedScale, AnimatedSlide, AnimationSpec, ContainerValues, ImplicitlyAnimatedState,
    ImplicitlyAnimatedWidget, PositionValues, TweenAnimationBuilder, TweenBuilderFn,
};
pub use animated_list::{
    ANIMATED_LIST_DURATION, AnimatedItemBuilder, AnimatedList, AnimatedRemovedItemBuilder,
    SliverAnimatedList, SliverAnimatedListState,
};
pub use animated_size::{
    AnimatedCrossFade, AnimatedCrossFadeState, AnimatedSize, AnimatedSizeState, AnimatedSizeWidgetState,
    AnimatedSwitcher, AnimatedSwitcherState, CrossFadeState, RenderAnimatedSize, SwitcherTransitionBuilder,
};
pub use async_work::AsyncWake;
pub use basic::{
    Align, Center, ClipOval, ClipPath, ClipRRect, ClipRect, ColoredBox, Column, ConstrainedBox, Container,
    DecoratedBox, Expanded, Flex, Flexible, LimitedBox, Opacity, Padding, Positioned, RepaintBoundary, Row,
    SizedBox, Spacer, Stack, Transform,
};
pub use builder::{Builder, StatefulBuilder, StatefulBuilderFn, StatefulBuilderState};
pub use clipboard::{Clipboard, ClipboardError, ClipboardService, MemoryClipboard};
pub use composited::{CompositedTransformFollower, CompositedTransformTarget, LayerLink};
pub use context::{BuildCx, Callback, EventCx, OwnerContext, StateHandle, ValueCallback};
pub use custom::{
    Baseline, CustomMultiChildLayout, CustomPaint, CustomPainter, CustomSingleChildLayout, LayoutId,
    LayoutIdData, MultiChildLayoutCx, MultiChildLayoutDelegate, PhysicalModel, RenderBaseline,
    RenderCustomMultiChildLayout, RenderCustomPaint, RenderCustomSingleChildLayout, RenderPhysicalModel,
    RenderUnconstrainedBox, SingleChildLayoutDelegate, UnconstrainedBox, Visibility,
};
pub use dismissible::{
    ConfirmDismissCallback, DismissDirection, DismissDirectionCallback, Dismissible, DismissibleState,
};
pub use drag_target::{
    DragAnchor, DragTarget, DragTargetBuilder, DragTargetDetails, DragTargetState, DragTargetWillAccept,
    Draggable, DraggableCanceledCallback, DraggableDetails, DraggableState, LongPressDraggable,
};
pub use editable_text::{
    CURSOR_BLINK_HALF_PERIOD, EditableText, EditableTextState, FieldKeyEventCallback,
    SelectionChangedCallback, SelectionChangedCause,
};
pub use element::ElementId;
pub use error::{BuildError, FrameError};
pub use extra::{
    AbsorbPointer, AspectRatio, FittedBox, FractionalTranslation, FractionallySizedBox, IgnorePointer,
    IndexedStack, IntrinsicHeight, IntrinsicWidth, Offstage, OverflowBox, RotatedBox, SizedOverflowBox, Wrap,
};
pub use focus::{FocusHandle, FocusId, KeyEventCallback, UnfocusDisposition};
pub use focus_widgets::{Focus, FocusScope, FocusState, FocusTraversalGroup};
pub use gesture_detector::{GestureCallback, GestureDetector, RawGestureDetector, RecognizerFactory};
pub use heroes::{
    CreateRectTween, Hero, HeroController, HeroControllerScope, HeroFlightDirection,
    HeroFlightShuttleBuilder, HeroPlaceholderBuilder, HeroState, RectTween, linear_rect_tween,
};
pub use image::{
    Image, ImageErrorBuilder, ImageFrameBuilder, ImageKey, ImageProvider, ImageState, RawImage,
    SYNC_DECODE_MAX_BYTES, precache_image,
};
pub use input::{GestureHandler, PointerEventCallback};
pub use interactive_viewer::{InteractiveViewer, InteractiveViewerState, PanAxis, TransformationController};
pub use keep_alive::{AutomaticKeepAlive, AutomaticKeepAliveState, KeepAlive, KeepAliveNotification};
pub use key::{GlobalKey, Key, UniqueKey, ValueKey};
pub use keyboard::{
    HardwareKeyboard, KeyEvent, KeyEventKind, KeyEventResult, LogicalKey, Modifiers, PhysicalKey,
};
pub use layout_builder::{
    LayoutBuilder, LayoutBuilderRequests, LayoutBuilderState, LayoutWidgetBuilder, OrientationBuilder,
    RenderLayoutBuilder,
};
pub use listener::{
    HitTestBehavior, Listener, MouseCursor, MouseRegion, RenderMouseRegion, RenderPointerListener,
};
pub use media_query::{Brightness, MediaQuery, MediaQueryData, Orientation};
pub use molt_gestures as gestures;
pub use molt_gestures::{
    DragDownDetails, DragEndDetails, DragStartBehavior, DragStartDetails, DragUpdateDetails,
    LongPressDownDetails, LongPressEndDetails, LongPressMoveUpdateDetails, LongPressStartDetails,
    PointerButtons, PointerDeviceKind, PointerEvent, PointerEventKind, PointerId, ScaleEndDetails,
    ScaleStartDetails, ScaleUpdateDetails, TapDownDetails, TapUpDetails, Velocity,
};
pub use molt_render::SliverGridDelegate;
pub use molt_scroll as scroll;
pub use molt_scroll::{
    BouncingScrollPhysics, ClampingScrollPhysics, FixedScrollMetrics, PageScrollPhysics, ScrollDirection,
    ScrollMetrics, ScrollNotification, ScrollNotificationKind, ScrollPhysics, ScrollPosition,
    ScrollPositionAlignmentPolicy, ScrollbarConfig, ScrollbarGeometry,
};
pub use molt_semantics::{
    SemanticsAction, SemanticsActions, SemanticsConfiguration, SemanticsFlag, SemanticsFlags,
    SemanticsProperties,
};
pub use navigator::{
    ModalRoute, ModalRouteData, NamedPageBuilder, Navigator, NavigatorHandle, NavigatorObserver,
    NavigatorState, PopInvokedCallback, PopScope, Route, RouteFactory, RouteId, RouteRef, RouteResult,
    RouteResultCallback, RouteSettings, WillPopScope,
};
pub use notification::{Notification, NotificationCallback, NotificationListener};
pub use overlay::{
    Overlay, OverlayChildBuilder, OverlayEntry, OverlayEntryBuilder, OverlayEntryId, OverlayHandle,
    OverlayPortal, OverlayPortalController, OverlayPortalState, OverlayState, RenderTheater,
};
pub use owner::{BuildOwner, FrameOutput, MAX_LAYOUT_ROUNDS};
pub use page_view::{PageController, PageView, PageViewState};
pub use pages::{PageRoute, PageTransition, RouteTransitionBuilder, cupertino_values, fade_upwards_values};
pub use platform::{DefaultTargetPlatform, TargetPlatform};
pub use reorderable_list::{
    DEFAULT_AUTO_SCROLL_VELOCITY_SCALAR, IndexedWidgetBuilder, REORDER_ITEM_DURATION, ReorderCallback,
    ReorderItemProxyDecorator, ReorderableDelayedDragStartListener, ReorderableDragStartListener,
    ReorderableList, ReorderableListView, SliverReorderableList, SliverReorderableListState,
    cancel_item_drag, end_item_drag, start_item_drag, update_item_drag,
};
pub use routes::{
    DEFAULT_DIALOG_BARRIER_COLOR, MENU_SCREEN_PADDING, MENU_VERTICAL_PADDING, ModalBarrier, PopupMenuLayout,
    PopupRoute, RawDialogRoute, RelativeRect, show_general_dialog,
};
pub use safe_area::{PLACEHOLDER_COLOR, Placeholder, PrimaryScrollController, SafeArea, safe_insets};
pub use scheduler::{FrameCallbackId, PersistentFrameCallbackId, SchedulerPhase};
pub use scroll_view::{CustomScrollView, GridView, ListView, ScrollView, SingleChildScrollView};
pub use scrollable::{
    SCROLL_ACTION_DURATION, SCROLL_LINE_INCREMENT, SCROLL_PAGE_FACTOR, ScrollBehavior, ScrollConfiguration,
    ScrollController, Scrollable, ScrollableHandle, ScrollableState, to_scroll_axis_direction,
};
pub use scrollbar::{SCROLLBAR_FADE_DURATION, SCROLLBAR_TIME_TO_FADE, Scrollbar, ScrollbarState};
pub use selectable_text::{SelectableText, SelectableTextState};
pub use semantics::{BlockSemantics, ExcludeSemantics, IndexedSemantics, MergeSemantics, Semantics};
pub use sliver::{
    FindChildIndexCallback, LazySliverState, SemanticIndexCallback, SliverChildBuilder,
    SliverChildBuilderDelegate, SliverChildDelegate, SliverChildListDelegate, SliverFillRemaining,
    SliverFillViewport, SliverFixedExtentList, SliverGrid, SliverList, SliverPadding, SliverToBoxAdapter,
};
pub use sliver_header::{
    SliverIgnorePointer, SliverOffstage, SliverOpacity, SliverPersistentHeader,
    SliverPersistentHeaderDelegate, SliverPersistentHeaderState, SliverSafeArea, SliverVisibility,
};
pub use table::{
    RenderTable, Table, TableBorder, TableCell, TableCellParentData, TableCellVerticalAlignment,
    TableColumnWidth, TableRow,
};
pub use text::{
    AlignDirectional, DefaultTextStyle, DefaultTextStyleData, Directionality, MergeDefaultTextStyle,
    PaddingDirectional, PositionedDirectional, RichText, Text, TextContent,
};
pub use text_editing_controller::{ControllerId, ControllerListener, TextEditingController};
pub use text_editing_intents::{
    CopySelectionTextIntent, DefaultTextEditingShortcuts, DeleteCharacterIntent, DeleteToLineBreakIntent,
    DeleteToNextWordBoundaryIntent, DoNothingAndStopPropagationTextIntent,
    ExpandSelectionToDocumentBoundaryIntent, ExpandSelectionToLineBreakIntent,
    ExtendSelectionByCharacterIntent, ExtendSelectionToDocumentBoundaryIntent,
    ExtendSelectionToLineBreakIntent, ExtendSelectionToNextParagraphBoundaryIntent,
    ExtendSelectionToNextParagraphBoundaryOrCaretLocationIntent, ExtendSelectionToNextWordBoundaryIntent,
    ExtendSelectionToNextWordBoundaryOrCaretLocationIntent, ExtendSelectionVerticallyToAdjacentLineIntent,
    ExtendSelectionVerticallyToAdjacentPageIntent, PasteTextIntent, RedoTextIntent,
    ScrollToDocumentBoundaryIntent, SelectAllTextIntent, TransposeCharactersIntent, UndoTextIntent,
    text_editing_shortcuts,
};
pub use text_input::{
    TextInput, TextInputAction, TextInputClient, TextInputConfiguration, TextInputConnection, TextInputEvent,
    TextInputState, TextInputType,
};
pub use text_selection::{TAP_COUNT_SLOP, TAP_COUNT_TIMEOUT};
pub use transitions::{FadeTransition, RotationTransition, ScaleTransition, SizeTransition, SlideTransition};
pub use traversal::{TraversalDirection, TraversalEdgeBehavior, TraversalPolicy};
pub use viewport::{ShrinkWrappingViewport, SingleChildViewport, Viewport};
pub use widget::{
    Children, InheritedMarker, InheritedWidget, IntoWidget, ParentDataMarker, ParentDataWidget, RenderMut,
    RenderObjectMarker, RenderObjectWidget, State, StatefulMarker, StatefulWidget, StatelessMarker,
    StatelessWidget, UpdateKind, Widget, WidgetKind, WidgetMarker,
};
