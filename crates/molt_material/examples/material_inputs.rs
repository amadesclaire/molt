//! A Material 3 gallery of inputs: a form of text fields with validation,
//! a dropdown menu, a classic dropdown button, autocomplete, segmented
//! buttons, a range slider and list tiles with checkboxes, switches and
//! radios, with a switch between the light and dark themes.
//!
//! ```text
//! cargo run -p molt_material --example material_inputs
//! cargo run -p molt_material --example material_inputs -- --screenshot inputs.png
//! ```

use molt_core::{Color, CrossAxisAlignment, EdgeInsets, Size};
use molt_material::{
    AppBar, Autocomplete, AutovalidateMode, ButtonSegment, CheckboxListTile, DropdownButton, DropdownMenu,
    DropdownMenuEntry, DropdownMenuItem, FilledButton, Form, FormHandle, Icon, Icons, InputDecoration,
    MaterialApp, RadioListTile, RangeSlider, RangeValues, Scaffold, SegmentedButton, Switch, SwitchListTile,
    TextField, TextFormField, ThemeData, ThemeMode,
};
use molt_shell::{ShellError, WindowConfig, run_or_screenshot};
use molt_widgets::{
    BuildCx, Column, GlobalKey, IntoWidget, Padding, Row, SingleChildScrollView, SizedBox, State,
    StatefulWidget, Text, Widget,
};

/// The window's logical size.
pub const SIZE: Size = Size::new(720.0, 900.0);

const FRUITS: [&str; 6] = ["Apple", "Banana", "Cherry", "Grape", "Mango", "Orange"];

/// The gallery of inputs.
pub struct Inputs;

/// The values the inputs show.
pub struct InputsState {
    dark: bool,
    form_key: GlobalKey,
    submitted: Option<String>,
    fruit: Option<usize>,
    size: Option<u8>,
    view: Vec<u8>,
    range: RangeValues,
    newsletter: bool,
    wifi: bool,
    plan: u8,
}

impl StatefulWidget for Inputs {
    type State = InputsState;

    fn create_state(&self) -> InputsState {
        InputsState {
            dark: false,
            form_key: GlobalKey::new(),
            submitted: None,
            fruit: Some(1),
            size: Some(2),
            view: vec![1],
            range: RangeValues::new(20.0, 60.0),
            newsletter: true,
            wifi: false,
            plan: 0,
        }
    }
}

fn section<M>(title: &str, content: impl IntoWidget<M>) -> Widget {
    Column::new([
        Text::new(title.to_owned()).into_widget(),
        SizedBox::new(0.0, 8.0).into_widget(),
        content.into_widget(),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .into_widget()
}

type Handle = molt_widgets::StateHandle<InputsState>;

impl InputsState {
    /// A form of three validated fields and a submit button.
    fn form(&self, h: Handle) -> Widget {
        let key = self.form_key;
        let name = TextFormField::new()
            .decoration(
                InputDecoration::filled_variant()
                    .label_text("Name")
                    .helper_text("As on your card"),
            )
            .validator(|s| s.trim().is_empty().then(|| "Enter a name".to_owned()));
        let email = TextFormField::new()
            .decoration(
                InputDecoration::outlined()
                    .label_text("Email")
                    .prefix_icon(Icon::new(Icons::person())),
            )
            .validator(|s| (!s.contains('@')).then(|| "Enter a valid address".to_owned()));
        let mut bio = TextFormField::new().decoration(
            InputDecoration::outlined()
                .label_text("About you")
                .hint_text("A few words"),
        );
        bio.max_length = Some(80);
        bio.max_lines = Some(3);
        let submit = FilledButton::new(Text::new("Submit")).on_pressed(move |cx| {
            let Some(form) = FormHandle::from_key(cx, &key) else {
                return;
            };
            let message = if form.validate(cx) {
                form.save(cx);
                "Saved".to_owned()
            } else {
                "Fix the errors above".to_owned()
            };
            h.set_state(cx, |s| s.submitted = Some(message));
        });
        let status = Text::new(self.submitted.clone().unwrap_or_default());
        Form::new(
            Column::new([
                name.into_widget(),
                email.into_widget(),
                bio.into_widget(),
                Row::new([submit.into_widget(), status.into_widget()])
                    .spacing(16.0)
                    .into_widget(),
            ])
            .spacing(12.0)
            .cross_axis_alignment(CrossAxisAlignment::Stretch),
        )
        .autovalidate_mode(AutovalidateMode::OnUserInteraction)
        .into_widget()
        .with_key(key)
    }

    /// A dropdown menu, a dropdown button and an autocomplete field.
    fn pickers(&self, h: Handle) -> Widget {
        let entries = FRUITS
            .iter()
            .enumerate()
            .map(|(i, label)| DropdownMenuEntry::new(i, *label))
            .collect();
        let mut menu = DropdownMenu::new(entries)
            .label("Fruit")
            .enable_filter(true)
            .on_selected(move |cx, v| {
                h.set_state(cx, |s| s.fruit = v);
            });
        if let Some(fruit) = self.fruit {
            menu = menu.initial_selection(fruit);
        }
        let sizes = ["Small", "Medium", "Large"]
            .iter()
            .zip(1_u8..)
            .map(|(label, v)| DropdownMenuItem::new(v, Text::new(*label)))
            .collect();
        let button = DropdownButton::new(sizes, self.size).on_changed(move |cx, v| {
            h.set_state(cx, |s| s.size = v);
        });
        let autocomplete = Autocomplete::new(|query: &str| {
            let q = query.to_lowercase();
            if q.is_empty() {
                return Vec::new();
            }
            FRUITS
                .iter()
                .filter(|f| f.to_lowercase().contains(&q))
                .map(|f| (*f).to_owned())
                .collect()
        })
        .decoration(InputDecoration::outlined().label_text("Search fruit"));
        Column::new([
            Row::new([menu.into_widget(), button.into_widget()])
                .spacing(24.0)
                .cross_axis_alignment(CrossAxisAlignment::Center)
                .into_widget(),
            SizedBox::from_options(Some(320.0), None)
                .child(autocomplete)
                .into_widget(),
        ])
        .spacing(12.0)
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .into_widget()
    }

    /// Segmented buttons and a range slider.
    fn choices(&self, h: Handle) -> Widget {
        let segments = vec![
            ButtonSegment::new(0_u8)
                .label("Day")
                .icon(Icon::new(Icons::star())),
            ButtonSegment::new(1).label("Week"),
            ButtonSegment::new(2).label("Month"),
        ];
        let segmented =
            SegmentedButton::new(segments, self.view.clone()).on_selection_changed(move |cx, v| {
                h.set_state(cx, |s| s.view = v);
            });
        let range = self.range;
        let slider = RangeSlider::new(range)
            .range(0.0, 100.0)
            .divisions(20)
            .on_changed(move |cx, v| {
                h.set_state(cx, |s| s.range = v);
            });
        Column::new([
            SizedBox::from_options(Some(360.0), None)
                .child(segmented)
                .into_widget(),
            slider.into_widget(),
            Text::new(format!("{:.0} to {:.0}", range.start, range.end)).into_widget(),
        ])
        .spacing(8.0)
        .cross_axis_alignment(CrossAxisAlignment::Start)
        .into_widget()
    }

    /// List tiles with a checkbox, a switch and radios.
    fn tiles(&self, h: Handle) -> Widget {
        let mut children = vec![
            CheckboxListTile::new(self.newsletter)
                .title(Text::new("Newsletter"))
                .subtitle(Text::new("A short email every month"))
                .on_changed(move |cx, v| {
                    h.set_state(cx, |s| s.newsletter = v.unwrap_or(false));
                })
                .into_widget(),
            SwitchListTile::new(self.wifi)
                .title(Text::new("Wi-Fi"))
                .on_changed(move |cx, v| {
                    h.set_state(cx, |s| s.wifi = v);
                })
                .into_widget(),
        ];
        for (plan, label) in [(0_u8, "Free"), (1, "Pro")] {
            children.push(
                RadioListTile::new(plan, Some(self.plan))
                    .title(Text::new(label))
                    .on_changed(move |cx, v| {
                        h.set_state(cx, |s| s.plan = v.unwrap_or(0));
                    })
                    .into_widget(),
            );
        }
        Column::new(children).into_widget()
    }
}

impl State<Inputs> for InputsState {
    fn build(&mut self, _widget: &Inputs, cx: &mut BuildCx<'_>) -> Widget {
        let h = cx.handle::<Self>();
        let content = Column::new([
            section("Form", self.form(h)),
            section("Pickers", self.pickers(h)),
            section("Choices", self.choices(h)),
            section("List tiles", self.tiles(h)),
            section(
                "Plain field",
                TextField::new().with_decoration(InputDecoration::filled_variant().label_text("Notes")),
            ),
        ])
        .spacing(24.0)
        .cross_axis_alignment(CrossAxisAlignment::Stretch);
        let scaffold = Scaffold::new()
            .app_bar(
                AppBar::new()
                    .title(Text::new("Inputs"))
                    .actions([Switch::new(self.dark)
                        .on_changed(move |cx, v| {
                            h.set_state(cx, |s| s.dark = v);
                        })
                        .into_widget()]),
            )
            .body(SingleChildScrollView::new(
                Padding::new(EdgeInsets::all(16.0)).child(content),
            ));
        let seed = Color::from_rgba8(0x67, 0x50, 0xA4, 0xFF);
        MaterialApp::new(scaffold)
            .theme(ThemeData::light())
            .dark_theme(ThemeData::from_seed(seed, molt_material::Brightness::Dark))
            .theme_mode(if self.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            })
            .title("Material inputs")
            .into_widget()
    }
}

/// The window settings.
pub fn window_config() -> WindowConfig {
    WindowConfig {
        background: Color::WHITE,
        ..WindowConfig::new("Material inputs", SIZE)
    }
}

fn main() -> Result<(), ShellError> {
    run_or_screenshot(Inputs, window_config())
}
