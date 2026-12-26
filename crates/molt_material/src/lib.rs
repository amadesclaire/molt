//! A port of the core of Flutter's Material library (Material 3) on top of
//! [`molt_widgets`].

mod app;
mod app_bar;
mod autocomplete;
mod badge;
mod banner;
mod bottom_app_bar;
mod bottom_sheet;
mod button_style;
mod buttons;
mod calendar_date_picker;
mod card;
mod checkbox;
mod checkbox_list_tile;
mod chip;
mod color_scheme;
mod date;
mod dialog;
mod divider;
mod drawer;
mod dropdown;
mod expansion;
mod fab;
mod form;
pub mod hct;
mod icon_button;
mod icon_theme;
mod icons;
mod ink;
mod input_decorator;
mod input_padding;
mod list_tile;
mod material;
mod menu;
mod navigation_bar;
mod navigation_rail;
mod page_transitions;
mod progress;
mod radio;
mod range_slider;
mod scaffold;
mod scaffold_messenger;
mod segmented_button;
mod selection_handles;
mod shape;
mod slider;
mod sliver_app_bar;
mod snack_bar;
mod state;
mod switch;
mod tabs;
mod text_field;
mod text_form_field;
mod text_selection_toolbar;
mod text_theme;
mod theme;
mod toggleable;
mod tooltip;

mod date_picker_dialog;
mod time_picker;

pub use app::{MaterialApp, ThemeMode};
pub use app_bar::{AppBar, LEADING_WIDTH, TITLE_SPACING, TOOLBAR_HEIGHT, ToolbarLayout};
pub use autocomplete::{
    AUTOCOMPLETE_OPTIONS_MAX_HEIGHT, Autocomplete, AutocompleteState, DisplayStringForOption, OptionSelected,
    OptionsBuilder,
};
pub use badge::{BADGE_LARGE_SIZE, BADGE_SMALL_SIZE, Badge, RenderBadgeLayout};
pub use banner::{
    MATERIAL_BANNER_TRANSITION_DURATION, MaterialBanner, MaterialBannerThemeData, banner_height_factor,
};
pub use bottom_app_bar::{BOTTOM_APP_BAR_HEIGHT, BottomAppBar};
pub use bottom_sheet::{
    BOTTOM_SHEET_BARRIER_COLOR, BOTTOM_SHEET_CLOSE_PROGRESS_THRESHOLD, BOTTOM_SHEET_CURVE,
    BOTTOM_SHEET_ENTER_DURATION, BOTTOM_SHEET_EXIT_DURATION, BOTTOM_SHEET_MAX_WIDTH,
    BOTTOM_SHEET_MIN_FLING_VELOCITY, BottomSheet, BottomSheetThemeData, DRAG_HANDLE_AREA, DRAG_HANDLE_SIZE,
    ModalBottomSheetLayout, ModalBottomSheetRoute, ModalSheetState, bottom_sheet_should_dismiss,
    show_modal_bottom_sheet,
};
pub use button_style::{ButtonStyle, MaterialTapTargetSize, ResolvedButtonStyle};
pub use buttons::{
    ButtonCallbacks, ButtonStyleButton, ButtonStyleButtonState, ElevatedButton, FilledButton, OutlinedButton,
    TextButton, button_constraints, elevated_button_defaults, filled_button_defaults,
    filled_tonal_button_defaults, outlined_button_defaults, state_layer, text_button_defaults,
};
pub use calendar_date_picker::{
    CALENDAR_SUB_HEADER_HEIGHT, CalendarDatePicker, CalendarDatePickerState, DAY_PICKER_ROW_HEIGHT,
    DatePickerMode, MONTH_SCROLL_DURATION, SelectableDayPredicate,
};
pub use card::{CARD_MARGIN, CARD_RADIUS, Card, CardVariant};
pub use checkbox::{CHECKBOX_SIZE, Checkbox, CheckboxPainter, CheckboxState};
pub use checkbox_list_tile::{CheckboxListTile, ListTileControlAffinity, RadioListTile, SwitchListTile};
pub use chip::{CHIP_HEIGHT, CHIP_ICON_SIZE, CHIP_RADIUS, Chip};
pub use color_scheme::{Brightness, ColorScheme};
pub use date::{Date, DayPeriod, TimeOfDay, Weekday, days_in_month, is_leap_year};
pub use date_picker_dialog::{
    DATE_PICKER_CALENDAR_WIDTH, DATE_PICKER_HEADER_HEIGHT, DATE_PICKER_INPUT_WIDTH, DatePickerDialog,
    DatePickerDialogState, DatePickerEntryMode, show_date_picker,
};
pub use dialog::{
    AlertDialog, DIALOG_BARRIER_COLOR, DIALOG_INSET_PADDING, DIALOG_MAX_WIDTH, DIALOG_MIN_WIDTH,
    DIALOG_TRANSITION_DURATION, Dialog, DialogRoute, DialogThemeData, SimpleDialog, SimpleDialogOption,
    dialog_transition_values, show_dialog,
};
pub use divider::{DIVIDER_SPACE, DIVIDER_THICKNESS, Divider, VerticalDivider};
pub use drawer::{
    DRAWER_EDGE_DRAG_WIDTH, DRAWER_MIN_FLING_VELOCITY, DRAWER_SCRIM_COLOR, DRAWER_SETTLE_DURATION,
    DRAWER_WIDTH, Drawer, DrawerAlignment, DrawerThemeData, NAVIGATION_DRAWER_DESTINATION_HEIGHT,
    NavigationDrawer, NavigationDrawerChild, NavigationDrawerDestination, ScaffoldHandle, ScaffoldState,
};
pub use dropdown::{
    DROPDOWN_MENU_ITEM_HEIGHT, DropdownButton, DropdownButtonFormField, DropdownButtonState, DropdownMenu,
    DropdownMenuEntry, DropdownMenuItem, DropdownMenuState, MENU_VERTICAL_PADDING, SelectedCallback,
    arrow_drop_down, arrow_drop_up,
};
pub use expansion::{EXPANSION_DURATION, ExpansionTile, ExpansionTileState};
pub use fab::{
    FAB_SEGUE_DURATION, FAB_TURN_INTERVAL, FabSize, FloatingActionButton, FloatingActionButtonTransition,
    FloatingActionButtonTransitionState, fab_entrance_values,
};
pub use form::{
    AutovalidateMode, Form, FormContext, FormField, FormFieldBuilder, FormFieldHandle, FormFieldReset,
    FormFieldSetter, FormFieldState, FormFieldValidator, FormHandle, FormState,
};
pub use icon_button::{IconButton, IconButtonVariant, icon_button_defaults};
pub use icon_theme::{DEFAULT_ICON_SIZE, IconTheme, IconThemeData, MergeIconTheme};
pub use icons::{ICON_BOX, Icon, IconData, IconPainter, Icons};
pub use ink::{
    HIGHLIGHT_FADE_DURATION, HOVER_FADE_DURATION, InkPainter, InkWell, InkWellState, RIPPLE_CANCEL_DURATION,
    RIPPLE_FADE_IN_DURATION, RIPPLE_FADE_OUT_DURATION, RIPPLE_RADIUS_DURATION, RipplePaint,
    UNCONFIRMED_RIPPLE_DURATION,
};
pub use input_decorator::{
    DECORATOR_TRANSITION_DURATION, DecoratorConfig, DecoratorSlot, DecoratorStates, FLOATING_LABEL_SCALE,
    FloatingLabelBehavior, INPUT_BORDER_RADIUS, InputBorder, InputDecoration, InputDecorationTheme,
    InputDecorator, InputDecoratorState, MIN_INTERACTIVE_DIMENSION, OUTLINE_GAP_PADDING,
    RenderInputDecorator, SUBTEXT_GAP,
};
pub use input_padding::{InputPadding, RenderInputPadding};
pub use list_tile::{
    LIST_TILE_MIN_LEADING_WIDTH, LIST_TILE_MIN_VERTICAL_PADDING, LIST_TILE_PADDING, LIST_TILE_TITLE_GAP,
    ListTile,
};
pub use material::{
    InkFeature, InkFeatureId, InkFeaturePainter, Material, MaterialInkController, MaterialShapeBox,
    MaterialState, MaterialType, RenderMaterialShape, alpha_blend, apply_surface_tint, paint_shape_shadow,
    surface_tint_opacity,
};
pub use menu::{
    CheckedPopupMenuItem, MENU_CLOSE_INTERVAL_END, MENU_DIVIDER_HEIGHT, MENU_DURATION,
    MENU_HORIZONTAL_PADDING, MENU_ITEM_HEIGHT, MENU_MAX_WIDTH, MENU_MIN_WIDTH, MENU_WIDTH_STEP,
    PopupMenuButton, PopupMenuDivider, PopupMenuEntry, PopupMenuItem, PopupMenuItemBuilder, PopupMenuRoute,
    PopupMenuThemeData, popup_menu_item_opacity, popup_menu_transition_values, relative_rect_in_overlay,
    show_menu,
};
pub use navigation_bar::{
    IndicatorPainter, NAVIGATION_ANIMATION_DURATION, NAVIGATION_BAR_HEIGHT, NAVIGATION_INDICATOR_SIZE,
    NavigationBar, NavigationBarState, NavigationDestination,
};
pub use navigation_rail::{
    NAVIGATION_RAIL_DESTINATION_HEIGHT, NAVIGATION_RAIL_DESTINATION_SPACING, NAVIGATION_RAIL_EXTENDED_WIDTH,
    NAVIGATION_RAIL_ICON_LABEL_SPACING, NAVIGATION_RAIL_INDICATOR_FADE_DURATION,
    NAVIGATION_RAIL_INDICATOR_HEIGHT, NAVIGATION_RAIL_INDICATOR_WIDTH, NAVIGATION_RAIL_SELECTION_DURATION,
    NAVIGATION_RAIL_WIDTH, NavigationRail, NavigationRailDestination, NavigationRailLabelType,
    NavigationRailState, NavigationRailThemeData, navigation_indicator_scale,
};
pub use page_transitions::{
    MATERIAL_PAGE_TRANSITION_DURATION, MaterialPageRoute, MaterialPageTransition, PageTransitionsTheme,
    ZoomPageTransition, ZoomPageTransitionState, build_page_transition, initial_route_names,
    zoom_enter_values, zoom_exit_values,
};
pub use progress::{
    CIRCULAR_INDETERMINATE_PERIOD, CIRCULAR_PROGRESS_SIZE, CIRCULAR_PROGRESS_STROKE,
    CircularProgressIndicator, CircularProgressPainter, LINEAR_INDETERMINATE_PERIOD, LINEAR_PROGRESS_HEIGHT,
    LinearProgressIndicator, LinearProgressPainter, ProgressIndicatorState,
};
pub use radio::{RADIO_INNER_RADIUS, RADIO_OUTER_RADIUS, Radio, RadioPainter, RadioState};
pub use range_slider::{
    RangeCallback, RangeSlider, RangeSliderPainter, RangeSliderState, RangeThumb, RangeValues,
};
pub use scaffold::{FAB_MARGIN, FloatingActionButtonLocation, Scaffold, ScaffoldLayout};
pub use scaffold_messenger::{
    MaterialBannerClosedReason, MessageId, ScaffoldMessenger, ScaffoldMessengerHandle,
    ScaffoldMessengerState, SnackBarClosedCallback,
};
pub use segmented_button::{
    ButtonSegment, SEGMENT_ICON_SIZE, SEGMENTED_BUTTON_HEIGHT, SegmentedButton, SelectionChanged,
};
pub use selection_handles::{
    SELECTION_HANDLE_HIT_SIZE, SELECTION_HANDLE_SIZE, SelectionHandlePainter, SelectionHandleType,
};
pub use shape::MaterialShape;
pub use slider::{
    SLIDER_ACTIVE_TRACK_EXTRA, SLIDER_HEIGHT, SLIDER_KEY_STEP, SLIDER_OVERLAY_RADIUS, SLIDER_PREFERRED_WIDTH,
    SLIDER_THUMB_RADIUS, SLIDER_TRACK_HEIGHT, SLIDER_TRACK_INSET, Slider, SliderPainter, SliderState,
};
pub use sliver_app_bar::{
    FlexibleSpaceBar, FlexibleSpaceBarSettings, SliverAppBar, flexible_space_t, flexible_space_values,
    sliver_app_bar_state,
};
pub use snack_bar::{
    SNACK_BAR_DISPLAY_DURATION, SNACK_BAR_FLOATING_MARGIN, SNACK_BAR_TRANSITION_DURATION,
    SNACK_BAR_VERTICAL_PADDING, SnackBar, SnackBarAction, SnackBarBehavior, SnackBarClosedReason,
    SnackBarThemeData, snack_bar_transition_values,
};
pub use state::{WidgetState, WidgetStateProperty, WidgetStates};
pub use switch::{
    SWITCH_THUMB_RADIUS_OFF, SWITCH_THUMB_RADIUS_ON, SWITCH_THUMB_RADIUS_PRESSED, SWITCH_TRACK_HEIGHT,
    SWITCH_TRACK_WIDTH, SWITCH_WIDTH, Switch, SwitchPainter, SwitchState,
};
pub use tabs::{
    DefaultTabController, RenderTabBar, RenderTabBarConfig, TAB_HEIGHT, TAB_INDICATOR_WEIGHT,
    TAB_LABEL_PADDING, TAB_SCROLL_DURATION, TAB_SCROLLABLE_START_OFFSET, TAB_TEXT_AND_ICON_HEIGHT, Tab,
    TabBar, TabBarThemeData, TabBarView, TabBarViewState, TabController, TabControllerState,
    TabIndicatorAnimation, elastic_edge_fraction,
};
pub use text_field::{TextField, TextFieldState, ToolbarKind};
pub use text_form_field::{TextFormField, TextFormFieldState, TextSaver, TextValidator};
pub use text_selection_toolbar::{
    ContextMenuButtonItem, ContextMenuButtonType, DESKTOP_TOOLBAR_WIDTH, DesktopTextSelectionToolbar,
    DesktopTextSelectionToolbarLayoutDelegate, TEXT_SELECTION_TOOLBAR_HEIGHT, TOOLBAR_CONTENT_DISTANCE,
    TOOLBAR_CONTENT_DISTANCE_BELOW, TOOLBAR_SCREEN_PADDING, TextSelectionToolbar,
    TextSelectionToolbarLayoutDelegate, toolbar_anchors, toolbar_color, toolbar_foreground_color,
};
pub use text_theme::TextTheme;
pub use theme::{
    AnimatedTheme, AnimatedThemeState, AppBarTheme, BadgeThemeData, CardTheme, CheckboxThemeData,
    ChipThemeData, DividerThemeData, FloatingActionButtonThemeData, ListTileThemeData,
    NavigationBarThemeData, ProgressIndicatorThemeData, RadioThemeData, SliderThemeData, SwitchThemeData,
    THEME_ANIMATION_DURATION, Theme, ThemeData,
};
pub use time_picker::{
    ClockDialPainter, TIME_PICKER_CENTER_DOT_RADIUS, TIME_PICKER_DIAL_SIZE, TIME_PICKER_HAND_WIDTH,
    TIME_PICKER_INNER_SELECTOR_RADIUS, TIME_PICKER_PORTRAIT_WIDTH, TIME_PICKER_SELECTOR_RADIUS, TimePicker,
    TimePickerDialog, TimePickerDialogState, TimePickerEntryMode, TimePickerMode, TimePickerState,
    dial_angle_for_hour, dial_angle_for_minute, dial_position_for_angle, parse_time_input, show_time_picker,
    time_from_dial_offset,
};
pub use toggleable::{RADIAL_REACTION_RADIUS, TOGGLE_DURATION};
pub use tooltip::{
    TOOLTIP_EXIT_DURATION, TOOLTIP_FADE_IN_DURATION, TOOLTIP_FADE_OUT_DURATION, TOOLTIP_MIN_HEIGHT,
    TOOLTIP_SCREEN_MARGIN, TOOLTIP_SHOW_DURATION, TOOLTIP_VERTICAL_OFFSET, Tooltip, TooltipState,
    TooltipThemeData, position_dependent_box,
};
