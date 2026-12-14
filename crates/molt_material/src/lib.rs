//! A port of the core of Flutter's Material library (Material 3) on top of
//! [`molt_widgets`].

mod app;
mod app_bar;
mod badge;
mod button_style;
mod buttons;
mod card;
mod checkbox;
mod chip;
mod color_scheme;
mod divider;
mod fab;
pub mod hct;
mod icon_button;
mod icon_theme;
mod icons;
mod ink;
mod input_decorator;
mod input_padding;
mod list_tile;
mod material;
mod navigation_bar;
mod progress;
mod radio;
mod scaffold;
mod shape;
mod slider;
mod state;
mod switch;
mod text_theme;
mod theme;
mod toggleable;

pub use app::{MaterialApp, ThemeMode};
pub use app_bar::{AppBar, LEADING_WIDTH, TITLE_SPACING, TOOLBAR_HEIGHT, ToolbarLayout};
pub use badge::{BADGE_LARGE_SIZE, BADGE_SMALL_SIZE, Badge, RenderBadgeLayout};
pub use button_style::{ButtonStyle, MaterialTapTargetSize, ResolvedButtonStyle};
pub use buttons::{
    ButtonCallbacks, ButtonStyleButton, ButtonStyleButtonState, ElevatedButton, FilledButton, OutlinedButton,
    TextButton, button_constraints, elevated_button_defaults, filled_button_defaults,
    filled_tonal_button_defaults, outlined_button_defaults, state_layer, text_button_defaults,
};
pub use card::{CARD_MARGIN, CARD_RADIUS, Card, CardVariant};
pub use checkbox::{CHECKBOX_SIZE, Checkbox, CheckboxPainter, CheckboxState};
pub use chip::{CHIP_HEIGHT, CHIP_ICON_SIZE, CHIP_RADIUS, Chip};
pub use color_scheme::{Brightness, ColorScheme};
pub use divider::{DIVIDER_SPACE, DIVIDER_THICKNESS, Divider, VerticalDivider};
pub use fab::{FabSize, FloatingActionButton};
pub use icon_button::{IconButton, IconButtonVariant, icon_button_defaults};
pub use icon_theme::{DEFAULT_ICON_SIZE, IconTheme, IconThemeData, MergeIconTheme};
pub use icons::{ICON_BOX, Icon, IconData, IconPainter, Icons};
pub use ink::{
    HIGHLIGHT_FADE_DURATION, HOVER_FADE_DURATION, InkPainter, InkWell, InkWellState, RIPPLE_CANCEL_DURATION,
    RIPPLE_FADE_IN_DURATION, RIPPLE_FADE_OUT_DURATION, RIPPLE_RADIUS_DURATION, RipplePaint,
    UNCONFIRMED_RIPPLE_DURATION,
};
pub use input_decorator::{
    FloatingLabelBehavior, InputBorder, InputDecoration, InputDecorationTheme, InputDecorator,
    InputDecoratorState, RenderInputDecorator,
};
pub use input_padding::{InputPadding, RenderInputPadding};
pub use list_tile::{
    LIST_TILE_MIN_LEADING_WIDTH, LIST_TILE_MIN_VERTICAL_PADDING, LIST_TILE_PADDING, LIST_TILE_TITLE_GAP,
    ListTile,
};
pub use material::{
    Material, MaterialShapeBox, MaterialType, RenderMaterialShape, alpha_blend, apply_surface_tint,
    paint_shape_shadow, surface_tint_opacity,
};
pub use navigation_bar::{
    IndicatorPainter, NAVIGATION_ANIMATION_DURATION, NAVIGATION_BAR_HEIGHT, NAVIGATION_INDICATOR_SIZE,
    NavigationBar, NavigationBarState, NavigationDestination,
};
pub use progress::{
    CIRCULAR_INDETERMINATE_PERIOD, CIRCULAR_PROGRESS_SIZE, CIRCULAR_PROGRESS_STROKE,
    CircularProgressIndicator, CircularProgressPainter, LINEAR_INDETERMINATE_PERIOD, LINEAR_PROGRESS_HEIGHT,
    LinearProgressIndicator, LinearProgressPainter, ProgressIndicatorState,
};
pub use radio::{RADIO_INNER_RADIUS, RADIO_OUTER_RADIUS, Radio, RadioPainter, RadioState};
pub use scaffold::{FAB_MARGIN, FloatingActionButtonLocation, Scaffold, ScaffoldLayout};
pub use shape::MaterialShape;
pub use slider::{
    SLIDER_ACTIVE_TRACK_EXTRA, SLIDER_HEIGHT, SLIDER_KEY_STEP, SLIDER_OVERLAY_RADIUS, SLIDER_PREFERRED_WIDTH,
    SLIDER_THUMB_RADIUS, SLIDER_TRACK_HEIGHT, SLIDER_TRACK_INSET, Slider, SliderPainter, SliderState,
};
pub use state::{WidgetState, WidgetStateProperty, WidgetStates};
pub use switch::{
    SWITCH_THUMB_RADIUS_OFF, SWITCH_THUMB_RADIUS_ON, SWITCH_THUMB_RADIUS_PRESSED, SWITCH_TRACK_HEIGHT,
    SWITCH_TRACK_WIDTH, SWITCH_WIDTH, Switch, SwitchPainter, SwitchState,
};
pub use text_theme::TextTheme;
pub use theme::{
    AnimatedTheme, AnimatedThemeState, AppBarTheme, BadgeThemeData, CardTheme, CheckboxThemeData,
    ChipThemeData, DividerThemeData, FloatingActionButtonThemeData, ListTileThemeData,
    NavigationBarThemeData, ProgressIndicatorThemeData, RadioThemeData, SliderThemeData, SwitchThemeData,
    THEME_ANIMATION_DURATION, Theme, ThemeData,
};
pub use toggleable::{RADIAL_REACTION_RADIUS, TOGGLE_DURATION};
