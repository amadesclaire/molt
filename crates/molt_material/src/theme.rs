//! The app-wide visual configuration. Flutter's `ThemeData`, `Theme` and
//! `AnimatedTheme`, plus the component themes of the components in this
//! crate.

use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, Curve, curves};
use molt_core::{Clip, Color, EdgeInsets, EdgeInsetsDirectional};
use molt_paint::BorderSide;
use molt_text::TextStyle;
use molt_widgets::{BuildCx, InheritedWidget, IntoWidget, State, StatefulWidget, StatelessWidget, Widget};

use crate::button_style::{ButtonStyle, MaterialTapTargetSize};
use crate::color_scheme::{Brightness, ColorScheme};
use crate::icon_theme::{IconTheme, IconThemeData};
use crate::shape::MaterialShape;
use crate::state::WidgetStateProperty;
use crate::text_theme::TextTheme;

/// Overrides for [`FloatingActionButton`](crate::FloatingActionButton)s.
/// Flutter's `FloatingActionButtonThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct FloatingActionButtonThemeData {
    pub background_color: Option<Color>,
    pub foreground_color: Option<Color>,
    pub elevation: Option<f64>,
    pub hover_elevation: Option<f64>,
    pub focus_elevation: Option<f64>,
    pub highlight_elevation: Option<f64>,
    pub shape: Option<MaterialShape>,
}

/// Overrides for [`AppBar`](crate::AppBar)s. Flutter's `AppBarTheme`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct AppBarTheme {
    pub background_color: Option<Color>,
    pub foreground_color: Option<Color>,
    pub elevation: Option<f64>,
    pub shadow_color: Option<Color>,
    pub surface_tint_color: Option<Color>,
    pub toolbar_height: Option<f64>,
    pub title_text_style: Option<TextStyle>,
    pub center_title: Option<bool>,
    pub title_spacing: Option<f64>,
}

/// Overrides for [`Card`](crate::Card)s. Flutter's `CardTheme`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct CardTheme {
    pub color: Option<Color>,
    pub shadow_color: Option<Color>,
    pub surface_tint_color: Option<Color>,
    pub elevation: Option<f64>,
    pub margin: Option<EdgeInsets>,
    pub shape: Option<MaterialShape>,
    pub clip_behavior: Option<Clip>,
}

/// Overrides for [`Divider`](crate::Divider)s. Flutter's
/// `DividerThemeData`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct DividerThemeData {
    pub color: Option<Color>,
    pub space: Option<f64>,
    pub thickness: Option<f64>,
    pub indent: Option<f64>,
    pub end_indent: Option<f64>,
}

/// Overrides for [`ListTile`](crate::ListTile)s. Flutter's
/// `ListTileThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct ListTileThemeData {
    pub dense: Option<bool>,
    pub tile_color: Option<Color>,
    pub selected_tile_color: Option<Color>,
    pub selected_color: Option<Color>,
    pub icon_color: Option<Color>,
    pub text_color: Option<Color>,
    pub content_padding: Option<EdgeInsetsDirectional>,
    pub min_leading_width: Option<f64>,
    pub horizontal_title_gap: Option<f64>,
    pub title_text_style: Option<TextStyle>,
    pub subtitle_text_style: Option<TextStyle>,
}

/// Overrides for [`Chip`](crate::Chip)s. Flutter's `ChipThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct ChipThemeData {
    pub background_color: Option<Color>,
    pub side: Option<BorderSide>,
    pub shape: Option<MaterialShape>,
    pub label_style: Option<TextStyle>,
    pub padding: Option<EdgeInsets>,
    pub label_padding: Option<EdgeInsets>,
    pub delete_icon_color: Option<Color>,
    pub icon_color: Option<Color>,
}

/// Overrides for [`Badge`](crate::Badge)s. Flutter's `BadgeThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct BadgeThemeData {
    pub background_color: Option<Color>,
    pub text_color: Option<Color>,
    pub small_size: Option<f64>,
    pub large_size: Option<f64>,
    pub text_style: Option<TextStyle>,
    pub padding: Option<EdgeInsets>,
}

/// Overrides for [`NavigationBar`](crate::NavigationBar)s. Flutter's
/// `NavigationBarThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct NavigationBarThemeData {
    pub background_color: Option<Color>,
    pub height: Option<f64>,
    pub elevation: Option<f64>,
    pub shadow_color: Option<Color>,
    pub surface_tint_color: Option<Color>,
    pub indicator_color: Option<Color>,
    pub indicator_shape: Option<MaterialShape>,
    pub label_text_style: Option<WidgetStateProperty<TextStyle>>,
    pub icon_theme: Option<WidgetStateProperty<IconThemeData>>,
}

/// Overrides for [`Checkbox`](crate::Checkbox)es. Flutter's
/// `CheckboxThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct CheckboxThemeData {
    pub fill_color: Option<WidgetStateProperty<Color>>,
    pub check_color: Option<WidgetStateProperty<Color>>,
    pub overlay_color: Option<WidgetStateProperty<Color>>,
    pub side_color: Option<WidgetStateProperty<Color>>,
    pub splash_radius: Option<f64>,
}

/// Overrides for [`Radio`](crate::Radio)s. Flutter's `RadioThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct RadioThemeData {
    pub fill_color: Option<WidgetStateProperty<Color>>,
    pub overlay_color: Option<WidgetStateProperty<Color>>,
    pub splash_radius: Option<f64>,
}

/// Overrides for [`Switch`](crate::Switch)es. Flutter's
/// `SwitchThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct SwitchThemeData {
    pub thumb_color: Option<WidgetStateProperty<Color>>,
    pub track_color: Option<WidgetStateProperty<Color>>,
    pub track_outline_color: Option<WidgetStateProperty<Color>>,
    pub overlay_color: Option<WidgetStateProperty<Color>>,
}

/// Overrides for [`Slider`](crate::Slider)s. Flutter's `SliderThemeData`.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct SliderThemeData {
    pub active_track_color: Option<Color>,
    pub inactive_track_color: Option<Color>,
    pub thumb_color: Option<Color>,
    pub overlay_color: Option<Color>,
    pub active_tick_mark_color: Option<Color>,
    pub inactive_tick_mark_color: Option<Color>,
    pub track_height: Option<f64>,
    pub thumb_radius: Option<f64>,
    pub overlay_radius: Option<f64>,
}

/// Overrides for progress indicators. Flutter's
/// `ProgressIndicatorThemeData`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct ProgressIndicatorThemeData {
    pub color: Option<Color>,
    pub linear_track_color: Option<Color>,
    pub linear_min_height: Option<f64>,
    pub circular_track_color: Option<Color>,
}

/// The visual configuration of a Material app. Flutter's `ThemeData`
/// (Material 3 only; visual density, platform adaptations and the
/// Cupertino override are not ported).
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeData {
    /// Light or dark; always equal to `color_scheme.brightness` when built
    /// with [`ThemeData::from_color_scheme`].
    pub brightness: Brightness,
    /// The color roles.
    pub color_scheme: ColorScheme,
    /// The type scale, colored with `on_surface`.
    pub text_theme: TextTheme,
    /// Default icon theme. Material 3: `on_surface_variant`, size 24.
    pub icon_theme: IconThemeData,
    /// Behind a [`Scaffold`](crate::Scaffold)'s body. Material 3: `surface`.
    pub scaffold_background_color: Color,
    /// Default color of a canvas [`Material`](crate::Material). Material 3:
    /// `surface`.
    pub canvas_color: Color,
    /// Default divider color. Material 3: `outline_variant`.
    pub divider_color: Color,
    /// Shadow color. Material 3: `shadow`.
    pub shadow_color: Color,
    /// Touch target padding of buttons and selection controls.
    pub material_tap_target_size: MaterialTapTargetSize,
    /// Style overrides for [`ElevatedButton`](crate::ElevatedButton).
    pub elevated_button_style: Option<ButtonStyle>,
    /// Style overrides for [`FilledButton`](crate::FilledButton).
    pub filled_button_style: Option<ButtonStyle>,
    /// Style overrides for [`OutlinedButton`](crate::OutlinedButton).
    pub outlined_button_style: Option<ButtonStyle>,
    /// Style overrides for [`TextButton`](crate::TextButton).
    pub text_button_style: Option<ButtonStyle>,
    /// Style overrides for [`IconButton`](crate::IconButton).
    pub icon_button_style: Option<ButtonStyle>,
    /// Floating action button overrides.
    pub floating_action_button_theme: FloatingActionButtonThemeData,
    /// App bar overrides.
    pub app_bar_theme: AppBarTheme,
    /// Card overrides.
    pub card_theme: CardTheme,
    /// Divider overrides.
    pub divider_theme: DividerThemeData,
    /// List tile overrides.
    pub list_tile_theme: ListTileThemeData,
    /// Chip overrides.
    pub chip_theme: ChipThemeData,
    /// Badge overrides.
    pub badge_theme: BadgeThemeData,
    /// Navigation bar overrides.
    pub navigation_bar_theme: NavigationBarThemeData,
    /// Checkbox overrides.
    pub checkbox_theme: CheckboxThemeData,
    /// Radio overrides.
    pub radio_theme: RadioThemeData,
    /// Switch overrides.
    pub switch_theme: SwitchThemeData,
    /// Slider overrides.
    pub slider_theme: SliderThemeData,
    /// Progress indicator overrides.
    pub progress_indicator_theme: ProgressIndicatorThemeData,
    /// Page transition per platform.
    pub page_transitions_theme: crate::page_transitions::PageTransitionsTheme,
    /// Dialog overrides.
    pub dialog_theme: crate::dialog::DialogThemeData,
    /// Snack bar overrides.
    pub snack_bar_theme: crate::snack_bar::SnackBarThemeData,
    /// Material banner overrides.
    pub banner_theme: crate::banner::MaterialBannerThemeData,
    /// Popup menu overrides.
    pub popup_menu_theme: crate::menu::PopupMenuThemeData,
    /// Tooltip overrides.
    pub tooltip_theme: crate::tooltip::TooltipThemeData,
    /// Drawer overrides.
    pub drawer_theme: crate::drawer::DrawerThemeData,
    /// Bottom sheet overrides.
    pub bottom_sheet_theme: crate::bottom_sheet::BottomSheetThemeData,
    /// Tab bar overrides.
    pub tab_bar_theme: crate::tabs::TabBarThemeData,
    /// Navigation rail overrides.
    pub navigation_rail_theme: crate::navigation_rail::NavigationRailThemeData,
    /// Text field decoration overrides.
    pub input_decoration_theme: crate::input_decorator::InputDecorationTheme,
}

impl ThemeData {
    /// The Material 3 baseline light theme. Flutter's `ThemeData()` with
    /// Material 3.
    pub fn light() -> Self {
        Self::from_color_scheme(ColorScheme::light())
    }

    /// The Material 3 baseline dark theme.
    pub fn dark() -> Self {
        Self::from_color_scheme(ColorScheme::dark())
    }

    /// A theme generated from a seed color. Flutter's
    /// `ThemeData(colorSchemeSeed: seed, brightness: brightness)`.
    pub fn from_seed(seed: Color, brightness: Brightness) -> Self {
        Self::from_color_scheme(ColorScheme::from_seed(seed, brightness))
    }

    /// A theme whose colors all derive from `scheme`, with no component
    /// overrides. Flutter's `ThemeData.from(colorScheme:)`.
    pub fn from_color_scheme(scheme: ColorScheme) -> Self {
        Self {
            brightness: scheme.brightness,
            color_scheme: scheme,
            text_theme: TextTheme::colored(scheme.on_surface),
            icon_theme: IconThemeData::new()
                .with_color(scheme.on_surface_variant)
                .with_size(24.0),
            scaffold_background_color: scheme.surface,
            canvas_color: scheme.surface,
            divider_color: scheme.outline_variant,
            shadow_color: scheme.shadow,
            material_tap_target_size: MaterialTapTargetSize::Padded,
            elevated_button_style: None,
            filled_button_style: None,
            outlined_button_style: None,
            text_button_style: None,
            icon_button_style: None,
            floating_action_button_theme: FloatingActionButtonThemeData::default(),
            app_bar_theme: AppBarTheme::default(),
            card_theme: CardTheme::default(),
            divider_theme: DividerThemeData::default(),
            list_tile_theme: ListTileThemeData::default(),
            chip_theme: ChipThemeData::default(),
            badge_theme: BadgeThemeData::default(),
            navigation_bar_theme: NavigationBarThemeData::default(),
            checkbox_theme: CheckboxThemeData::default(),
            radio_theme: RadioThemeData::default(),
            switch_theme: SwitchThemeData::default(),
            slider_theme: SliderThemeData::default(),
            progress_indicator_theme: ProgressIndicatorThemeData::default(),
            page_transitions_theme: crate::page_transitions::PageTransitionsTheme::default(),
            dialog_theme: crate::dialog::DialogThemeData::default(),
            snack_bar_theme: crate::snack_bar::SnackBarThemeData::default(),
            banner_theme: crate::banner::MaterialBannerThemeData::default(),
            popup_menu_theme: crate::menu::PopupMenuThemeData::default(),
            tooltip_theme: crate::tooltip::TooltipThemeData::default(),
            drawer_theme: crate::drawer::DrawerThemeData::default(),
            bottom_sheet_theme: crate::bottom_sheet::BottomSheetThemeData::default(),
            tab_bar_theme: crate::tabs::TabBarThemeData::default(),
            navigation_rail_theme: crate::navigation_rail::NavigationRailThemeData::default(),
            input_decoration_theme: crate::input_decorator::InputDecorationTheme::default(),
        }
    }

    /// Replaces the color scheme and every color derived from it (text and
    /// icon colors, backgrounds), keeping the component overrides.
    #[must_use]
    pub fn with_color_scheme(self, scheme: ColorScheme) -> Self {
        let base = Self::from_color_scheme(scheme);
        Self {
            elevated_button_style: self.elevated_button_style,
            filled_button_style: self.filled_button_style,
            outlined_button_style: self.outlined_button_style,
            text_button_style: self.text_button_style,
            icon_button_style: self.icon_button_style,
            floating_action_button_theme: self.floating_action_button_theme,
            app_bar_theme: self.app_bar_theme,
            card_theme: self.card_theme,
            divider_theme: self.divider_theme,
            list_tile_theme: self.list_tile_theme,
            chip_theme: self.chip_theme,
            badge_theme: self.badge_theme,
            navigation_bar_theme: self.navigation_bar_theme,
            checkbox_theme: self.checkbox_theme,
            radio_theme: self.radio_theme,
            switch_theme: self.switch_theme,
            slider_theme: self.slider_theme,
            progress_indicator_theme: self.progress_indicator_theme,
            page_transitions_theme: self.page_transitions_theme,
            dialog_theme: self.dialog_theme,
            snack_bar_theme: self.snack_bar_theme,
            banner_theme: self.banner_theme,
            popup_menu_theme: self.popup_menu_theme,
            tooltip_theme: self.tooltip_theme,
            drawer_theme: self.drawer_theme,
            bottom_sheet_theme: self.bottom_sheet_theme,
            tab_bar_theme: self.tab_bar_theme,
            navigation_rail_theme: self.navigation_rail_theme,
            input_decoration_theme: self.input_decoration_theme,
            material_tap_target_size: self.material_tap_target_size,
            ..base
        }
    }

    /// Interpolates the colors of two themes (scheme, text and icon
    /// colors, backgrounds). Everything else switches at the midpoint.
    /// Flutter's `ThemeData.lerp`, limited to colors.
    pub fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        let scheme = ColorScheme::lerp(&a.color_scheme, &b.color_scheme, t);
        #[allow(clippy::cast_possible_truncation)]
        let t32 = t as f32;
        let l = |x: Color, y: Color| Color::lerp(x, y, t32);
        let rest = if t < 0.5 { a } else { b };
        let text_color = l(a.color_scheme.on_surface, b.color_scheme.on_surface);
        Self {
            brightness: scheme.brightness,
            color_scheme: scheme,
            text_theme: rest.text_theme.apply_color(text_color),
            icon_theme: IconThemeData {
                color: match (a.icon_theme.color, b.icon_theme.color) {
                    (Some(x), Some(y)) => Some(l(x, y)),
                    (x, y) => {
                        if t < 0.5 {
                            x
                        } else {
                            y
                        }
                    }
                },
                ..rest.icon_theme
            },
            scaffold_background_color: l(a.scaffold_background_color, b.scaffold_background_color),
            canvas_color: l(a.canvas_color, b.canvas_color),
            divider_color: l(a.divider_color, b.divider_color),
            shadow_color: l(a.shadow_color, b.shadow_color),
            ..rest.clone()
        }
    }
}

impl Default for ThemeData {
    fn default() -> Self {
        Self::light()
    }
}

/// The inherited part of [`Theme`].
#[derive(Clone, Debug)]
struct InheritedTheme {
    data: Rc<ThemeData>,
    child: Widget,
}

impl InheritedWidget for InheritedTheme {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        !Rc::ptr_eq(&self.data, &old.data) && self.data != old.data
    }
}

/// Makes a [`ThemeData`] available to its subtree, and sets the icon theme
/// from it. Flutter's `Theme`.
#[derive(Clone, Debug)]
pub struct Theme {
    /// The theme.
    pub data: Rc<ThemeData>,
    /// The subtree.
    pub child: Widget,
}

impl Theme {
    /// Gives `child` the theme `data`.
    pub fn new<M>(data: impl Into<Rc<ThemeData>>, child: impl IntoWidget<M>) -> Self {
        Self {
            data: data.into(),
            child: child.into_widget(),
        }
    }

    /// The nearest theme, registering a dependency, or the baseline light
    /// theme when there is none (Flutter's `ThemeData.fallback()`).
    pub fn of(cx: &mut BuildCx<'_>) -> Rc<ThemeData> {
        Self::maybe_of(cx).unwrap_or_else(|| Rc::new(ThemeData::light()))
    }

    /// The nearest theme, registering a dependency.
    pub fn maybe_of(cx: &mut BuildCx<'_>) -> Option<Rc<ThemeData>> {
        cx.depend_on::<InheritedTheme>().map(|t| Rc::clone(&t.data))
    }
}

impl StatelessWidget for Theme {
    fn build(&self, _cx: &mut BuildCx<'_>) -> Widget {
        InheritedTheme {
            data: Rc::clone(&self.data),
            child: IconTheme::new(self.data.icon_theme, self.child.clone()).into_widget(),
        }
        .into_widget()
    }
}

/// The default duration of theme animations, Flutter's
/// `kThemeAnimationDuration`.
pub const THEME_ANIMATION_DURATION: Duration = Duration::from_millis(200);

/// A [`Theme`] that animates its colors to a new [`ThemeData`] over
/// `duration`. Flutter's `AnimatedTheme`, interpolating with
/// [`ThemeData::lerp`].
#[derive(Clone, Debug)]
pub struct AnimatedTheme {
    /// The target theme.
    pub data: Rc<ThemeData>,
    /// How long a change takes.
    pub duration: Duration,
    /// The subtree.
    pub child: Widget,
}

impl AnimatedTheme {
    /// Animates `child`'s theme to `data` over the default 200 ms.
    pub fn new<M>(data: impl Into<Rc<ThemeData>>, child: impl IntoWidget<M>) -> Self {
        Self {
            data: data.into(),
            duration: THEME_ANIMATION_DURATION,
            child: child.into_widget(),
        }
    }

    /// Sets the duration.
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }
}

/// The state of an [`AnimatedTheme`].
#[derive(Debug)]
pub struct AnimatedThemeState {
    from: Rc<ThemeData>,
    to: Rc<ThemeData>,
    controller: AnimationController,
}

impl StatefulWidget for AnimatedTheme {
    type State = AnimatedThemeState;

    fn create_state(&self) -> AnimatedThemeState {
        AnimatedThemeState {
            from: Rc::clone(&self.data),
            to: Rc::clone(&self.data),
            controller: AnimationController::new(self.duration).with_value(1.0),
        }
    }
}

impl AnimatedThemeState {
    fn current(&self) -> Rc<ThemeData> {
        let t = curves::LINEAR.transform(self.controller.value());
        if t >= 1.0 {
            Rc::clone(&self.to)
        } else {
            Rc::new(ThemeData::lerp(&self.from, &self.to, t))
        }
    }
}

impl State<AnimatedTheme> for AnimatedThemeState {
    fn did_update_widget_with_cx(&mut self, _old: &AnimatedTheme, new: &AnimatedTheme, cx: &mut BuildCx<'_>) {
        if *new.data != *self.to {
            self.from = self.current();
            self.to = Rc::clone(&new.data);
            self.controller.duration = new.duration;
            self.controller.forward(Some(0.0));
            cx.start_ticker();
        }
    }

    fn on_tick(&mut self, _widget: &AnimatedTheme, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let result = self.controller.tick(elapsed);
        if result.changed {
            cx.mark_needs_build();
        }
        if !result.animating {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &AnimatedTheme, _cx: &mut BuildCx<'_>) -> Widget {
        Theme {
            data: self.current(),
            child: widget.child.clone(),
        }
        .into_widget()
    }
}
