//! A port of the core of Flutter's Material library (Material 3) on top of
//! [`molt_widgets`].

mod app;
mod button_style;
mod buttons;
mod color_scheme;
mod fab;
pub mod hct;
mod icon_button;
mod icon_theme;
mod icons;
mod ink;
mod input_padding;
mod material;
mod shape;
mod state;
mod text_theme;
mod theme;

pub use button_style::{ButtonStyle, MaterialTapTargetSize, ResolvedButtonStyle};
pub use color_scheme::{Brightness, ColorScheme};
pub use icon_theme::{DEFAULT_ICON_SIZE, IconTheme, IconThemeData, MergeIconTheme};
pub use shape::MaterialShape;
pub use state::{WidgetState, WidgetStateProperty, WidgetStates};
pub use text_theme::TextTheme;
pub use theme::{
    AnimatedTheme, AnimatedThemeState, AppBarTheme, BadgeThemeData, CardTheme, CheckboxThemeData, ChipThemeData,
    DividerThemeData, FloatingActionButtonThemeData, ListTileThemeData, NavigationBarThemeData,
    ProgressIndicatorThemeData, RadioThemeData, SliderThemeData, SwitchThemeData, THEME_ANIMATION_DURATION, Theme,
    ThemeData,
};
pub use icons::{ICON_BOX, Icon, IconData, IconPainter, Icons};
pub use ink::{
    HIGHLIGHT_FADE_DURATION, HOVER_FADE_DURATION, InkPainter, InkWell, InkWellState, RIPPLE_CANCEL_DURATION,
    RIPPLE_FADE_IN_DURATION, RIPPLE_FADE_OUT_DURATION, RIPPLE_RADIUS_DURATION, RipplePaint,
    UNCONFIRMED_RIPPLE_DURATION,
};
pub use material::{
    Material, MaterialShapeBox, MaterialType, RenderMaterialShape, alpha_blend, apply_surface_tint,
    surface_tint_opacity,
};
pub use buttons::{
    ButtonCallbacks, ButtonStyleButton, ButtonStyleButtonState, ElevatedButton, FilledButton, OutlinedButton,
    TextButton, button_constraints, elevated_button_defaults, filled_button_defaults, filled_tonal_button_defaults,
    outlined_button_defaults, state_layer, text_button_defaults,
};
pub use fab::{FabSize, FloatingActionButton};
pub use icon_button::{IconButton, IconButtonVariant, icon_button_defaults};
pub use input_padding::{InputPadding, RenderInputPadding};
pub use app::{MaterialApp, ThemeMode};
