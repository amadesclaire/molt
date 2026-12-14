#![allow(clippy::unwrap_used, missing_docs)]
use molt_core::{Offset, Size, EdgeInsets};
use molt_material::*;
use molt_widgets::testing::WidgetTester;
use molt_widgets::*;
fn dd() -> Widget {
    let entries = ["Apple", "Banana", "Cherry"].into_iter().enumerate().map(|(i, l)| DropdownMenuEntry::new(i, l)).collect();
    Padding::new(EdgeInsets::all(16.0)).child(DropdownMenu::new(entries).label("Fruit")).into_widget()
}
fn run(name: &str, home: Widget, h: f64) {
    let mut t = WidgetTester::with_size(Size::new(320.0, h));
    t.owner_mut().set_deterministic_cursor(true);
    t.pump_widget(MaterialApp::new(home)).unwrap();
    t.pump_and_settle().unwrap();
    t.tap_at(Offset::new(60.0, 44.0));
    t.pump_and_settle().unwrap();
    let e = *t.find_text("Apple").last().unwrap();
    for e in t.find_by_type::<CompositedTransformTarget>() { eprintln!("target {:?}", t.global_rect(e)); }
    for e in t.find_by_type::<Overlay>() { eprintln!("overlay {:?}", t.global_rect(e)); }
    eprintln!("{name} h={h} apple {:?}", t.global_rect(e).unwrap().top);
}
#[test]
fn probe() {
    run("plain", Align::new(molt_core::Alignment::TOP_LEFT).child(SizedBox::from_options(Some(320.0), None).child(dd())).into_widget(), 360.0);
}
