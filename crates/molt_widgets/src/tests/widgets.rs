//! The basic widgets produce the render objects and layout Flutter's do.

use molt_core::{Alignment, BoxConstraints, Color, EdgeInsets, Size};
use molt_paint::{BoxDecoration, DrawOp};
use molt_render::{RenderConstrainedBox, RenderPadding, RenderPositionedBox};

use super::assert_consistent;
use crate::testing::WidgetTester;
use crate::{
    Align, Builder, Center, ClipRect, ColoredBox, Column, ConstrainedBox, Container, DecoratedBox, Expanded,
    IntoWidget, Opacity, Padding, Positioned, RepaintBoundary, Row, SizedBox, Spacer, Stack, Transform,
};

fn tester() -> WidgetTester {
    WidgetTester::with_size(Size::new(200.0, 100.0))
}

#[test]
fn sized_box_variants() {
    let mut t = tester();
    t.pump_widget(Center::new().child(SizedBox::new(20.0, 30.0)))
        .unwrap();
    assert_eq!(
        t.size(super::find_one::<SizedBox>(&t)),
        Some(Size::new(20.0, 30.0))
    );
    t.pump_widget(Center::new().child(SizedBox::square(7.0))).unwrap();
    assert_eq!(t.size(super::find_one::<SizedBox>(&t)), Some(Size::new(7.0, 7.0)));
    t.pump_widget(Center::new().child(SizedBox::shrink())).unwrap();
    assert_eq!(t.size(super::find_one::<SizedBox>(&t)), Some(Size::ZERO));
    t.pump_widget(Center::new().child(SizedBox::expand())).unwrap();
    assert_eq!(
        t.size(super::find_one::<SizedBox>(&t)),
        Some(Size::new(200.0, 100.0))
    );
    let sized = super::find_one::<SizedBox>(&t);
    let render = t
        .owner()
        .render_tree()
        .object::<RenderConstrainedBox>(t.render_id(sized).unwrap());
    assert!(render.is_some());
}

#[test]
fn padding_and_align() {
    let mut t = tester();
    t.pump_widget(
        Padding::new(EdgeInsets::all(10.0))
            .child(Align::new(Alignment::BOTTOM_RIGHT).child(SizedBox::new(20.0, 20.0))),
    )
    .unwrap();
    let sized = super::find_one::<SizedBox>(&t);
    let rect = t.rect(sized).unwrap();
    assert_eq!((rect.left, rect.top), (170.0, 70.0));
    let padding = super::find_one::<Padding>(&t);
    assert_eq!(
        t.owner()
            .render_tree()
            .object::<RenderPadding>(t.render_id(padding).unwrap())
            .map(|p| p.padding),
        Some(EdgeInsets::all(10.0))
    );
    let align = super::find_one::<Align>(&t);
    assert!(
        t.owner()
            .render_tree()
            .object::<RenderPositionedBox>(t.render_id(align).unwrap())
            .is_some()
    );
}

#[test]
fn row_with_expanded_and_spacer() {
    let mut t = tester();
    t.pump_widget(Row::new([
        SizedBox::new(20.0, 10.0).into_widget(),
        Spacer::new().into_widget(),
        Expanded::new(ColoredBox::new(Color::RED)).flex(3.0).into_widget(),
    ]))
    .unwrap();
    let colored = super::find_one::<ColoredBox>(&t);
    // 180 free pixels: spacer takes 1/4, the colored box 3/4.
    assert_eq!(t.size(colored).map(|s| s.width), Some(135.0));
    assert_eq!(t.rect(colored).map(|r| r.left), Some(65.0));
    assert_consistent(&t);
}

#[test]
fn column_stacks_vertically() {
    let mut t = tester();
    t.pump_widget(Column::new([
        SizedBox::new(10.0, 10.0).into_widget(),
        SizedBox::new(10.0, 15.0).into_widget(),
    ]))
    .unwrap();
    let boxes = t.find_by_type::<SizedBox>();
    assert_eq!(t.rect(boxes[1]).map(|r| r.top), Some(10.0));
}

#[test]
fn stack_and_positioned() {
    let mut t = tester();
    t.pump_widget(Stack::new([
        SizedBox::expand().into_widget(),
        Positioned::new(SizedBox::new(10.0, 10.0))
            .right(5.0)
            .bottom(5.0)
            .into_widget(),
    ]))
    .unwrap();
    let boxes = t.find_by_type::<SizedBox>();
    let rect = t.rect(boxes[1]).unwrap();
    assert_eq!((rect.left, rect.top), (185.0, 85.0));
    assert_consistent(&t);
}

#[test]
fn container_composes_like_flutter() {
    let mut t = tester();
    t.pump_widget(
        Center::new().child(
            Container::new()
                .width(50.0)
                .height(40.0)
                .padding(EdgeInsets::all(5.0))
                .margin(EdgeInsets::all(2.0))
                .color(Color::GREEN)
                .child(SizedBox::shrink()),
        ),
    )
    .unwrap();
    let container = super::find_one::<Container>(&t);
    // margin around the constrained box: 54 x 44.
    assert_eq!(t.size(container), Some(Size::new(54.0, 44.0)));
    let colored = super::find_one::<ColoredBox>(&t);
    assert_eq!(t.size(colored), Some(Size::new(50.0, 40.0)));
    // An empty container without tight constraints expands... unless
    // unbounded; here the incoming constraints are tight, so it fills.
    t.pump_widget(Container::new().color(Color::RED)).unwrap();
    assert_eq!(
        t.size(super::find_one::<Container>(&t)),
        Some(Size::new(200.0, 100.0))
    );
    // With decoration.
    t.pump_widget(
        Center::new().child(
            Container::new()
                .width(10.0)
                .height(10.0)
                .decoration(BoxDecoration::default().with_color(Color::BLUE)),
        ),
    )
    .unwrap();
    assert_eq!(t.find_by_type::<DecoratedBox>().len(), 1);
    assert_consistent(&t);
}

#[test]
fn opacity_clip_transform_and_repaint_boundary_paint() {
    let mut t = tester();
    let frame = t
        .pump_widget(RepaintBoundary::new(
            Opacity::new(0.5).child(
                ClipRect::new()
                    .child(Transform::new(molt_core::Affine::IDENTITY).child(ColoredBox::new(Color::RED))),
            ),
        ))
        .unwrap();
    // The root is a repaint boundary: its list is embedded or is the root list.
    let ops = frame.display_list.ops();
    assert!(!ops.is_empty());
    let flat = format!("{ops:?}");
    assert!(flat.contains("SaveLayer") || ops.iter().any(|op| matches!(op, DrawOp::DrawDisplayList(_))));
    assert_consistent(&t);
}

#[test]
fn constrained_box_and_builder() {
    let mut t = tester();
    t.pump_widget(Center::new().child(Builder::new(|_cx| {
        ConstrainedBox::new(BoxConstraints::tight(Size::new(12.0, 13.0))).into_widget()
    })))
    .unwrap();
    assert_eq!(
        t.size(super::find_one::<ConstrainedBox>(&t)),
        Some(Size::new(12.0, 13.0))
    );
}
