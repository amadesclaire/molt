//! A Material 3 gallery: buttons, selection controls, progress
//! indicators, list tiles in a card, chips, a floating action button and a
//! navigation bar, with a switch between the light and dark themes.
//!
//! ```text
//! cargo run -p molt_material --example material_gallery
//! cargo run -p molt_material --example material_gallery -- --screenshot gallery.png
//! ```

use molt_core::{BoxConstraints, Color, CrossAxisAlignment, EdgeInsets, MainAxisSize, Size};
use molt_material::{
    AppBar, Badge, Card, Checkbox, Chip, CircularProgressIndicator, Divider, ElevatedButton, FilledButton,
    FloatingActionButton, Icon, IconButton, Icons, LinearProgressIndicator, ListTile, MaterialApp,
    NavigationBar, NavigationDestination, OutlinedButton, Radio, Scaffold, Slider, Switch, TextButton,
    ThemeData, ThemeMode,
};
use molt_shell::{ShellError, WindowConfig, run_or_screenshot};
use molt_widgets::{
    BuildCx, Column, ConstrainedBox, IntoWidget, Padding, Row, SizedBox, State, StatefulWidget, Text, Widget,
};

/// The window's logical size.
pub const SIZE: Size = Size::new(720.0, 760.0);

/// The gallery and its settings.
pub struct Gallery;

/// The values the controls show.
pub struct GalleryState {
    dark: bool,
    checked: Option<bool>,
    radio: u8,
    switched: bool,
    slider: f64,
    taps: u32,
    destination: usize,
}

impl StatefulWidget for Gallery {
    type State = GalleryState;

    fn create_state(&self) -> GalleryState {
        GalleryState {
            dark: false,
            checked: Some(true),
            radio: 1,
            switched: true,
            slider: 0.4,
            taps: 0,
            destination: 0,
        }
    }
}

fn row(children: Vec<Widget>) -> Widget {
    Row::new(children)
        .spacing(8.0)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .into_widget()
}

impl State<Gallery> for GalleryState {
    #[allow(clippy::too_many_lines, reason = "one screen of widgets")]
    fn build(&mut self, _widget: &Gallery, cx: &mut BuildCx<'_>) -> Widget {
        let h = cx.handle::<Self>();
        let buttons = row(vec![
            ElevatedButton::new(Text::new("Elevated"))
                .on_pressed(move |cx| {
                    h.set_state(cx, |s| s.taps += 1);
                })
                .into_widget(),
            FilledButton::new(Text::new("Filled"))
                .on_pressed(move |cx| {
                    h.set_state(cx, |s| s.taps += 1);
                })
                .into_widget(),
            FilledButton::tonal(Text::new("Tonal"))
                .on_pressed(|_| {})
                .into_widget(),
            OutlinedButton::new(Text::new("Outlined"))
                .on_pressed(|_| {})
                .into_widget(),
            TextButton::new(Text::new("Text"))
                .on_pressed(|_| {})
                .into_widget(),
            TextButton::new(Text::new("Disabled")).into_widget(),
        ]);
        let controls = row(vec![
            Checkbox::tristate(self.checked)
                .on_changed(move |cx, v| {
                    h.set_state(cx, |s| s.checked = v);
                })
                .into_widget(),
            Radio::new(0_u8, Some(self.radio))
                .on_changed(move |cx, v| {
                    h.set_state(cx, |s| s.radio = v.unwrap_or(0));
                })
                .into_widget(),
            Radio::new(1_u8, Some(self.radio))
                .on_changed(move |cx, v| {
                    h.set_state(cx, |s| s.radio = v.unwrap_or(1));
                })
                .into_widget(),
            Switch::new(self.switched)
                .on_changed(move |cx, v| {
                    h.set_state(cx, |s| s.switched = v);
                })
                .into_widget(),
            Text::new("Dark").into_widget(),
            Switch::new(self.dark)
                .on_changed(move |cx, v| {
                    h.set_state(cx, |s| s.dark = v);
                })
                .into_widget(),
            IconButton::new(Icon::new(Icons::favorite()))
                .on_pressed(|_| {})
                .into_widget(),
            IconButton::filled(Icon::new(Icons::settings()))
                .on_pressed(|_| {})
                .into_widget(),
        ]);
        let slider = SizedBox::new(400.0, 48.0).child(
            Slider::new(self.slider)
                .divisions(10)
                .label(format!("{:.0}", self.slider * 100.0))
                .on_changed(move |cx, v| {
                    h.set_state(cx, |s| s.slider = v);
                }),
        );
        let progress = row(vec![
            SizedBox::new(240.0, 4.0)
                .child(LinearProgressIndicator::value(self.slider))
                .into_widget(),
            CircularProgressIndicator::value(self.slider).into_widget(),
            CircularProgressIndicator::new().into_widget(),
        ]);
        let card = ConstrainedBox::new(BoxConstraints::tight_for(Some(420.0), None)).child(Card::new(
            Column::new([
                ListTile::new()
                    .leading(Icon::new(Icons::person()))
                    .title(Text::new("Ada Lovelace"))
                    .subtitle(Text::new(format!("Tapped {} times", self.taps)))
                    .trailing(Icon::new(Icons::chevron_right()))
                    .on_tap(move |cx| {
                        h.set_state(cx, |s| s.taps += 1);
                    })
                    .into_widget(),
                Divider::new().height(1.0).into_widget(),
                ListTile::new()
                    .leading(Badge::count(self.taps, Icon::new(Icons::home())))
                    .title(Text::new("Selected tile"))
                    .selected(true)
                    .on_tap(|_| {})
                    .into_widget(),
            ])
            .main_axis_size(MainAxisSize::Min),
        ));
        let chips = row(vec![
            Chip::new(Text::new("Chip")).into_widget(),
            Chip::new(Text::new("Starred"))
                .avatar(Icon::new(Icons::star()))
                .into_widget(),
            Chip::new(Text::new("Remove")).on_deleted(|_| {}).into_widget(),
        ]);
        let body = Padding::new(EdgeInsets::all(16.0)).child(
            Column::new([
                buttons,
                controls,
                slider.into_widget(),
                progress,
                card.into_widget(),
                chips,
            ])
            .spacing(12.0)
            .cross_axis_alignment(CrossAxisAlignment::Start),
        );
        let scaffold = Scaffold::new()
            .app_bar(
                AppBar::new()
                    .leading(IconButton::new(Icon::new(Icons::menu())).on_pressed(|_| {}))
                    .title(Text::new("Material gallery"))
                    .actions([
                        IconButton::new(Icon::new(Icons::search()))
                            .on_pressed(|_| {})
                            .into_widget(),
                        IconButton::new(Icon::new(Icons::more_vert()))
                            .on_pressed(|_| {})
                            .into_widget(),
                    ]),
            )
            .body(body)
            .floating_action_button(FloatingActionButton::new(Icon::new(Icons::add())).on_pressed(
                move |cx| {
                    h.set_state(cx, |s| s.taps += 1);
                },
            ))
            .bottom_navigation_bar(
                NavigationBar::new([
                    NavigationDestination::new(Icon::new(Icons::home()), "Home"),
                    NavigationDestination::new(Icon::new(Icons::search()), "Search"),
                    NavigationDestination::new(Icon::new(Icons::settings()), "Settings"),
                ])
                .selected_index(self.destination)
                .on_destination_selected(move |cx, i| {
                    h.set_state(cx, |s| s.destination = i);
                }),
            );
        let seed = Color::from_rgba8(0x67, 0x50, 0xA4, 0xFF);
        MaterialApp::new(scaffold)
            .theme(ThemeData::light())
            .dark_theme(ThemeData::from_seed(seed, molt_material::Brightness::Dark))
            .theme_mode(if self.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            })
            .title("Material gallery")
            .into_widget()
    }
}

/// The window settings.
pub fn window_config() -> WindowConfig {
    WindowConfig {
        background: Color::WHITE,
        ..WindowConfig::new("Material gallery", SIZE)
    }
}

fn main() -> Result<(), ShellError> {
    run_or_screenshot(Gallery, window_config())
}
