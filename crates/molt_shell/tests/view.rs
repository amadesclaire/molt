//! The view wrapper (`MediaQuery` and `DefaultTargetPlatform`) of
//! `AppRunner::new_in_view`, headless.

#[allow(dead_code)]
#[path = "../examples/counter.rs"]
mod counter;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use molt_core::{Color, EdgeInsets, Offset, Size};
use molt_shell::{AppConfig, AppEvent, AppRunner, HeadlessApp, PointerKind, ViewConfig};
use molt_widgets::{
    Brightness, Builder, ColoredBox, IntoWidget, MediaQuery, MediaQueryData, StateHandle, TargetPlatform,
    Widget,
};

fn config() -> AppConfig {
    AppConfig {
        logical_size: Size::new(200.0, 100.0),
        scale_factor: 1.5,
        background: Color::WHITE,
    }
}

/// What the probe saw at each build.
type Seen = Rc<RefCell<Vec<(Option<MediaQueryData>, TargetPlatform)>>>;

/// A widget recording the `MediaQuery` and platform it sees at each build,
/// below a child that depends on neither and counts its builds.
fn probe(seen: &Seen, plain_builds: &Rc<Cell<u32>>) -> Widget {
    let seen = Rc::clone(seen);
    let plain_builds = Rc::clone(plain_builds);
    let plain = Builder::new(move |_| {
        plain_builds.set(plain_builds.get() + 1);
        ColoredBox::new(Color::BLUE).into_widget()
    })
    .into_widget();
    Builder::new(move |cx| {
        let data = MediaQuery::maybe_of(cx);
        let platform = TargetPlatform::of(cx);
        seen.borrow_mut().push((data, platform));
        plain.clone()
    })
    .into_widget()
}

fn ok<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("{error:?}"),
    }
}

fn last(seen: &Seen) -> (Option<MediaQueryData>, TargetPlatform) {
    match seen.borrow().last() {
        Some(entry) => *entry,
        None => panic!("the probe never built"),
    }
}

#[test]
fn plain_runner_has_no_media_query() {
    let seen = Seen::default();
    let builds = Rc::new(Cell::new(0));
    let mut app = ok(AppRunner::new(probe(&seen, &builds), config()));
    app.draw_frame().unwrap();
    assert_eq!(last(&seen), (None, TargetPlatform::host()));
    assert!(app.media_query_data().is_none());
    assert!(app.view_config().is_none());
    assert_eq!(app.app_root(), app.owner().root());
}

#[test]
fn the_view_wrapper_follows_size_scale_and_brightness() {
    let seen = Seen::default();
    let plain_builds = Rc::new(Cell::new(0));
    let view = ViewConfig::new().with_target_platform(TargetPlatform::MacOS);
    let mut app = ok(AppRunner::new_in_view(
        probe(&seen, &plain_builds),
        config(),
        view,
    ));
    app.draw_frame().unwrap();

    let expected = MediaQueryData::from_view(Size::new(200.0, 100.0), 1.5);
    assert_eq!(last(&seen), (Some(expected), TargetPlatform::MacOS));
    assert_eq!(app.media_query_data(), Some(expected));
    assert_eq!(expected.text_scale_factor, 1.0);
    assert_eq!(expected.padding, EdgeInsets::ZERO);
    assert_eq!(expected.platform_brightness, Brightness::Light);

    // The app root is below the wrapper.
    let app_root = app.app_root().unwrap();
    assert_ne!(Some(app_root), app.owner().root());
    assert!(app.owner().widget(app_root).unwrap().is::<Builder>());
    assert_eq!(plain_builds.get(), 1);

    // Nothing changed: no frame, no rebuild.
    app.draw_frame().unwrap();
    assert!(!app.needs_frame());
    assert!(!app.handle_event(AppEvent::PlatformBrightness(Brightness::Light)));

    // A resize rebuilds the dependent; the subtree it returns is the same
    // widget, so the plain child does not rebuild.
    assert!(app.handle_event(AppEvent::Resized {
        logical_size: Size::new(300.0, 120.0),
        scale_factor: 2.0,
    }));
    assert!(app.needs_frame());
    app.draw_frame().unwrap();
    let resized = MediaQueryData::from_view(Size::new(300.0, 120.0), 2.0);
    assert_eq!(last(&seen).0, Some(resized));
    assert_eq!(app.app_root(), Some(app_root), "the app's element survives");
    assert_eq!(plain_builds.get(), 1);

    assert!(app.handle_event(AppEvent::PlatformBrightness(Brightness::Dark)));
    app.draw_frame().unwrap();
    assert_eq!(
        last(&seen).0.map(|d| d.platform_brightness),
        Some(Brightness::Dark)
    );
    let builds = seen.borrow().len();

    // Other view settings, then a new root inside the same wrapper.
    app.set_view_config(
        app.view_config()
            .unwrap()
            .with_text_scale_factor(1.25)
            .with_padding(EdgeInsets::all(4.0)),
    );
    app.draw_frame().unwrap();
    let data = last(&seen).0.unwrap();
    assert_eq!(data.text_scale_factor, 1.25);
    assert_eq!(data.padding, EdgeInsets::all(4.0));
    assert_eq!(seen.borrow().len(), builds + 1);

    let other = Seen::default();
    app.set_root(probe(&other, &plain_builds)).unwrap();
    app.draw_frame().unwrap();
    assert_eq!(last(&other).0, Some(data));
    assert_eq!(last(&other).1, TargetPlatform::MacOS);
}

#[test]
fn counter_state_survives_resizes_in_a_view() {
    let mut app = ok(AppRunner::new_in_view(
        counter::app(),
        counter::window_config().app_config(1.0),
        ViewConfig::default(),
    ));
    app.draw_frame().unwrap();
    let center = Offset::new(200.0, 150.0);
    for _ in 0..2 {
        app.handle_event(AppEvent::PointerDown {
            pointer: 0,
            position: center,
            kind: PointerKind::Mouse,
        });
        app.handle_event(AppEvent::PointerUp {
            pointer: 0,
            position: center,
            kind: PointerKind::Mouse,
        });
        app.draw_frame().unwrap();
    }
    let count = |app: &AppRunner| {
        let owner = app.owner();
        let element = owner
            .descendants(owner.root().unwrap())
            .into_iter()
            .find(|&e| owner.widget(e).is_some_and(Widget::is::<counter::Counter>))
            .unwrap();
        StateHandle::<counter::CounterState>::new(element)
            .read(owner, |s| s.count)
            .unwrap()
    };
    assert_eq!(count(&app), 2);
    app.handle_event(AppEvent::Resized {
        logical_size: Size::new(500.0, 400.0),
        scale_factor: 1.0,
    });
    app.draw_frame().unwrap();
    assert_eq!(count(&app), 2);
}

#[test]
fn wrapping_in_a_view_does_not_change_the_pixels() {
    // The counter golden, rendered through the wrapper the window uses.
    let mut app = ok(HeadlessApp::new_in_view(
        counter::app(),
        counter::window_config().app_config(1.0),
        ViewConfig::default(),
    ));
    let (rgba, width, height) = app.render_to_rgba().unwrap();
    molt_harness::assert_golden!("counter_first_frame", rgba, width, height);
}
