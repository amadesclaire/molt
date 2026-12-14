//! A Material 3 gallery: buttons, selection controls, progress
//! indicators, list tiles in a card, chips, a floating action button and a
//! navigation bar, with a switch between the light and dark themes. The
//! drawer leads to pages of dialogs, menus, snack bars, banners, bottom
//! sheets and tooltips; tabs; a collapsing app bar with expansion tiles;
//! and a navigation rail over a bottom app bar.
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
                AppBar::new().title(Text::new("Material gallery")).actions([
                    IconButton::new(Icon::new(Icons::search()))
                        .on_pressed(|_| {})
                        .into_widget(),
                    IconButton::new(Icon::new(Icons::more_vert()))
                        .on_pressed(|_| {})
                        .into_widget(),
                ]),
            )
            .body(body)
            .drawer(pages::drawer())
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
        pages::routes(MaterialApp::new(scaffold))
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

/// The pages behind the drawer.
mod pages {
    use molt_core::{CrossAxisAlignment, EdgeInsets, MainAxisSize};
    use molt_material::{
        AlertDialog, BottomAppBar, DefaultTabController, ExpansionTile, FilledButton, FlexibleSpaceBar,
        FloatingActionButton, Icon, IconButton, Icons, ListTile, MaterialApp, MaterialBanner,
        NavigationDrawer, NavigationDrawerChild, NavigationDrawerDestination, NavigationRail,
        NavigationRailDestination, NavigationRailLabelType, OutlinedButton, PopupMenuButton,
        PopupMenuDivider, PopupMenuEntry, PopupMenuItem, Scaffold, ScaffoldMessenger, SimpleDialog,
        SimpleDialogOption, SliverAppBar, SnackBar, SnackBarAction, Tab, TabBar, TabBarView, TextButton,
        Tooltip, show_dialog, show_modal_bottom_sheet,
    };
    use molt_widgets::{
        BuildCx, Builder, Column, CustomScrollView, Expanded, IntoWidget, Navigator, Padding, Row, SizedBox,
        SliverToBoxAdapter, State, StatefulWidget, Text, Widget,
    };

    const PAGES: [(&str, &str); 4] = [
        ("/overlays", "Dialogs, menus and sheets"),
        ("/tabs", "Tabs"),
        ("/scrolling", "Collapsing app bar"),
        ("/rail", "Navigation rail"),
    ];

    /// Adds the pages to `app`.
    pub fn routes(app: MaterialApp) -> MaterialApp {
        app.route("/overlays", |_| overlays())
            .route("/tabs", |_| tabs())
            .route("/scrolling", |_| scrolling())
            .route("/rail", |_| RailPage.into_widget())
    }

    /// The home page's drawer, one destination per page.
    pub fn drawer() -> Widget {
        Builder::new(|cx| {
            let nav = Navigator::of(cx);
            let scaffold = Scaffold::of(cx);
            let mut children: Vec<NavigationDrawerChild> = vec![
                Padding::new(EdgeInsets::ltrb(28.0, 16.0, 16.0, 10.0))
                    .child(Text::new("Pages"))
                    .into_widget()
                    .into(),
            ];
            children.extend(PAGES.iter().map(|(_, label)| {
                NavigationDrawerDestination::new(Icon::new(Icons::chevron_right()), Text::new(*label)).into()
            }));
            NavigationDrawer::new(children)
                .on_destination_selected(move |cx, i| {
                    // Close the drawer, then open the page.
                    if let Some(scaffold) = scaffold {
                        scaffold.close_drawer(cx);
                    }
                    if let Some(nav) = nav {
                        nav.push_named(cx, PAGES[i].0, None, None);
                    }
                })
                .into_widget()
        })
        .into_widget()
    }

    fn page(title: &str, body: Widget) -> Widget {
        Scaffold::new()
            .app_bar(molt_material::AppBar::new().title(Text::new(title)))
            .body(body)
            .into_widget()
    }

    fn menu_items() -> Vec<PopupMenuEntry<u8>> {
        vec![
            PopupMenuItem::new(1, Text::new("Refresh")).into(),
            PopupMenuItem::new(2, Text::new("Settings")).into(),
            PopupMenuDivider::new(),
            PopupMenuItem::new(3, Text::new("Help")).into(),
        ]
    }

    fn alert(cx: &mut BuildCx<'_>) -> Widget {
        let nav = Navigator::of(cx);
        AlertDialog::new()
            .icon(Icon::new(Icons::delete()))
            .title(Text::new("Delete draft?"))
            .content(Text::new("The draft will be removed from this device."))
            .actions([
                TextButton::new(Text::new("Cancel"))
                    .on_pressed(move |cx| {
                        if let Some(nav) = nav {
                            nav.pop(cx);
                        }
                    })
                    .into_widget(),
                TextButton::new(Text::new("Delete"))
                    .on_pressed(move |cx| {
                        if let Some(nav) = nav {
                            nav.pop(cx);
                        }
                    })
                    .into_widget(),
            ])
            .into_widget()
    }

    fn simple(cx: &mut BuildCx<'_>) -> Widget {
        let nav = Navigator::of(cx);
        SimpleDialog::new(["Inbox", "Archive", "Trash"].map(|label| {
            SimpleDialogOption::new(Text::new(label))
                .on_pressed(move |cx| {
                    if let Some(nav) = nav {
                        nav.pop(cx);
                    }
                })
                .into_widget()
        }))
        .title(Text::new("Move to"))
        .into_widget()
    }

    fn sheet(_cx: &mut BuildCx<'_>) -> Widget {
        Column::new([
            ListTile::new()
                .leading(Icon::new(Icons::info()))
                .title(Text::new("Details"))
                .into_widget(),
            ListTile::new()
                .leading(Icon::new(Icons::edit()))
                .title(Text::new("Edit"))
                .into_widget(),
            ListTile::new()
                .leading(Icon::new(Icons::delete()))
                .title(Text::new("Delete"))
                .into_widget(),
        ])
        .main_axis_size(MainAxisSize::Min)
        .into_widget()
    }

    fn overlays() -> Widget {
        let body = Builder::new(|cx| {
            let nav = Navigator::of(cx);
            let messenger = ScaffoldMessenger::of(cx);
            let button =
                |label: &str, f: fn(&mut molt_widgets::EventCx<'_>, molt_widgets::NavigatorHandle)| {
                    OutlinedButton::new(Text::new(label))
                        .on_pressed(move |cx| {
                            if let Some(nav) = nav {
                                f(cx, nav);
                            }
                        })
                        .into_widget()
                };
            Padding::new(EdgeInsets::all(16.0))
                .child(
                    Column::new([
                        button("Alert dialog", |cx, nav| {
                            show_dialog(cx, nav, alert, None);
                        }),
                        button("Simple dialog", |cx, nav| {
                            show_dialog(cx, nav, simple, None);
                        }),
                        button("Bottom sheet", |cx, nav| {
                            show_modal_bottom_sheet(cx, nav, sheet, None);
                        }),
                        FilledButton::new(Text::new("Snack bar"))
                            .on_pressed(move |cx| {
                                if let Some(m) = messenger {
                                    m.show_snack_bar(
                                        cx,
                                        SnackBar::new(Text::new("Message archived"))
                                            .action(SnackBarAction::new("Undo", |_| {})),
                                    );
                                }
                            })
                            .into_widget(),
                        FilledButton::new(Text::new("Banner"))
                            .on_pressed(move |cx| {
                                if let Some(m) = messenger {
                                    let banner = MaterialBanner::new(
                                        Text::new("You are offline."),
                                        [TextButton::new(Text::new("Dismiss"))
                                            .on_pressed(move |cx| m.hide_current_material_banner(cx))
                                            .into_widget()],
                                    )
                                    .leading(Icon::new(Icons::warning()));
                                    m.show_material_banner(cx, banner);
                                }
                            })
                            .into_widget(),
                        Tooltip::new(
                            "Long press or hover",
                            IconButton::new(Icon::new(Icons::info())).on_pressed(|_| {}),
                        )
                        .into_widget(),
                    ])
                    .spacing(12.0)
                    .cross_axis_alignment(CrossAxisAlignment::Start),
                )
                .into_widget()
        });
        Scaffold::new()
            .app_bar(
                molt_material::AppBar::new()
                    .title(Text::new("Dialogs, menus and sheets"))
                    .actions([PopupMenuButton::new(menu_items).into_widget()]),
            )
            .body(body)
            .into_widget()
    }

    fn tabs() -> Widget {
        let tab_bar = TabBar::new([
            Tab::text("Home").with_icon(Icon::new(Icons::home())),
            Tab::text("Starred").with_icon(Icon::new(Icons::star())),
            Tab::text("Settings").with_icon(Icon::new(Icons::settings())),
        ]);
        let view = TabBarView::new(["Home", "Starred", "Settings"].map(|name| {
            Padding::new(EdgeInsets::all(16.0))
                .child(Text::new(format!("{name} page: swipe or tap a tab.")))
                .into_widget()
        }));
        DefaultTabController::new(
            3,
            page(
                "Tabs",
                Column::new([tab_bar.into_widget(), Expanded::new(view).into_widget()]).into_widget(),
            ),
        )
        .into_widget()
    }

    fn scrolling() -> Widget {
        let mut items: Vec<Widget> = vec![
            ExpansionTile::new(
                Text::new("More details"),
                ["First", "Second"].map(|t| ListTile::new().title(Text::new(t)).into_widget()),
            )
            .into_widget(),
        ];
        items.extend((1..=30).map(|i| {
            ListTile::new()
                .title(Text::new(format!("Item {i}")))
                .into_widget()
        }));
        Scaffold::new()
            .body(CustomScrollView::new(vec![
                SliverAppBar::new()
                    .pinned(true)
                    .expanded_height(180.0)
                    .flexible_space(FlexibleSpaceBar::new().title(Text::new("Collapsing app bar")))
                    .into_widget(),
                SliverToBoxAdapter::new(Column::new(items)).into_widget(),
            ]))
            .into_widget()
    }

    /// A navigation rail page that remembers its selection.
    struct RailPage;

    struct RailPageState {
        selected: usize,
    }

    impl StatefulWidget for RailPage {
        type State = RailPageState;

        fn create_state(&self) -> RailPageState {
            RailPageState { selected: 0 }
        }
    }

    impl State<RailPage> for RailPageState {
        fn build(&mut self, _widget: &RailPage, cx: &mut BuildCx<'_>) -> Widget {
            let h = cx.handle::<Self>();
            let rail = NavigationRail::new([
                NavigationRailDestination::new(Icon::new(Icons::home()), Text::new("Home")),
                NavigationRailDestination::new(Icon::new(Icons::search()), Text::new("Search")),
                NavigationRailDestination::new(Icon::new(Icons::settings()), Text::new("Settings")),
            ])
            .selected_index(self.selected)
            .label_type(NavigationRailLabelType::All)
            .leading(FloatingActionButton::new(Icon::new(Icons::edit())).on_pressed(|_| {}))
            .on_destination_selected(move |cx, i| {
                h.set_state(cx, |s| s.selected = i);
            });
            Scaffold::new()
                .app_bar(molt_material::AppBar::new().title(Text::new("Navigation rail")))
                .body(Row::new([
                    rail.into_widget(),
                    Expanded::new(
                        Padding::new(EdgeInsets::all(16.0))
                            .child(Text::new(format!("Destination {}", self.selected + 1))),
                    )
                    .into_widget(),
                ]))
                .bottom_navigation_bar(BottomAppBar::new(Row::new([
                    IconButton::new(Icon::new(Icons::menu()))
                        .on_pressed(|_| {})
                        .into_widget(),
                    IconButton::new(Icon::new(Icons::search()))
                        .on_pressed(|_| {})
                        .into_widget(),
                    SizedBox::new(8.0, 0.0).into_widget(),
                ])))
                .into_widget()
        }
    }
}

fn main() -> Result<(), ShellError> {
    run_or_screenshot(Gallery, window_config())
}
