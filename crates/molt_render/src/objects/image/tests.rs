use molt_core::{Alignment, BoxConstraints, BoxFit, Color, Offset, Rect, Size, TextDirection};
use molt_paint::{BlendMode, Canvas, ColorFilter, DrawOp, Image, ImageRepeat, paint_image};
use molt_semantics::{SemanticsFlag, SemanticsOwner, SemanticsProperties};

use super::RenderImage;
use crate::{Dirty, RenderPadding, RenderSemanticsAnnotations, RenderTree};

fn image(width: u32, height: u32) -> Image {
    Image::new(width, height, vec![0u8; (width * height * 4) as usize]).unwrap()
}

fn sized(image_size: Option<(u32, u32)>, width: Option<f64>, height: Option<f64>) -> RenderImage {
    let mut object = RenderImage::new(image_size.map(|(w, h)| image(w, h)));
    object.width = width;
    object.height = height;
    object
}

fn loose(w: f64, h: f64) -> BoxConstraints {
    BoxConstraints::loose(Size::new(w, h))
}

#[test]
fn sizing_table_matches_flutter() {
    let tight80 = BoxConstraints::tight(Size::new(80.0, 80.0));
    let unbounded = BoxConstraints::UNBOUNDED;
    let img = Some((200, 100));
    let none = None;
    #[rustfmt::skip]
    let table = [
        // (image, width, height, constraints, expected)
        (none, None, None, loose(300.0, 300.0), (0.0, 0.0)),
        (none, None, None, tight80, (80.0, 80.0)),
        (none, Some(40.0), None, loose(300.0, 300.0), (40.0, 0.0)),
        (none, None, Some(30.0), loose(300.0, 300.0), (0.0, 30.0)),
        (none, Some(40.0), Some(30.0), loose(300.0, 300.0), (40.0, 30.0)),
        (none, Some(40.0), Some(30.0), unbounded, (40.0, 30.0)),
        // Natural size when it fits.
        (img, None, None, loose(300.0, 300.0), (200.0, 100.0)),
        (img, None, None, unbounded, (200.0, 100.0)),
        // Shrinks keeping the aspect ratio.
        (img, None, None, loose(100.0, 100.0), (100.0, 50.0)),
        (img, None, None, loose(300.0, 20.0), (40.0, 20.0)),
        // Width only, height only: the other side follows the image.
        (img, Some(50.0), None, loose(300.0, 300.0), (50.0, 25.0)),
        (img, Some(50.0), None, unbounded, (50.0, 25.0)),
        (img, None, Some(50.0), loose(300.0, 300.0), (100.0, 50.0)),
        (img, None, Some(50.0), unbounded, (100.0, 50.0)),
        // Both: exactly that, aspect ratio ignored.
        (img, Some(30.0), Some(40.0), loose(300.0, 300.0), (30.0, 40.0)),
        // A fixed size larger than the constraints is clamped.
        (img, Some(500.0), None, loose(300.0, 300.0), (300.0, 150.0)),
        // Tight constraints win over everything.
        (img, None, None, tight80, (80.0, 80.0)),
        (img, Some(30.0), Some(40.0), tight80, (80.0, 80.0)),
        // A minimum larger than the image grows it, keeping the ratio.
        (img, None, None, BoxConstraints::new(300.0, 400.0, 0.0, f64::INFINITY), (300.0, 150.0)),
    ];
    for (i, (image_size, width, height, constraints, (w, h))) in table.into_iter().enumerate() {
        let object = sized(image_size, width, height);
        assert_eq!(
            object.size_for_constraints(constraints),
            Size::new(w, h),
            "row {i}"
        );
        let mut t = RenderTree::new();
        let id = t.insert(object);
        assert_eq!(t.dry_layout(id, constraints), Size::new(w, h), "dry row {i}");
        assert_eq!(t.layout(id, constraints), Ok(Size::new(w, h)), "layout row {i}");
    }
}

#[test]
fn scale_divides_the_natural_size() {
    let mut object = sized(Some((200, 100)), None, None);
    object.scale = 2.0;
    assert_eq!(
        object.size_for_constraints(BoxConstraints::UNBOUNDED),
        Size::new(100.0, 50.0)
    );
    object.scale = 0.0;
    assert_eq!(
        object.size_for_constraints(BoxConstraints::UNBOUNDED),
        Size::new(200.0, 100.0),
        "a non-positive scale counts as 1"
    );
}

#[test]
fn intrinsics_follow_the_image() {
    let mut t = RenderTree::new();
    let free = t.insert(sized(Some((200, 100)), None, None));
    assert_eq!(t.min_intrinsic_width(free, f64::INFINITY), 0.0);
    assert_eq!(t.max_intrinsic_width(free, f64::INFINITY), 200.0);
    assert_eq!(t.max_intrinsic_width(free, 50.0), 100.0);
    assert_eq!(t.min_intrinsic_height(free, f64::INFINITY), 0.0);
    assert_eq!(t.max_intrinsic_height(free, f64::INFINITY), 100.0);
    assert_eq!(t.max_intrinsic_height(free, 100.0), 50.0);

    let fixed = t.insert(sized(Some((200, 100)), Some(40.0), None));
    assert_eq!(t.min_intrinsic_width(fixed, f64::INFINITY), 40.0);
    assert_eq!(t.max_intrinsic_width(fixed, 10.0), 40.0);
    assert_eq!(t.min_intrinsic_height(fixed, f64::INFINITY), 20.0);
    // The fixed width yields to a tight intrinsic width, as in Flutter.
    assert_eq!(t.max_intrinsic_height(fixed, 60.0), 30.0);

    let empty = t.insert(sized(None, None, Some(30.0)));
    assert_eq!(t.max_intrinsic_width(empty, f64::INFINITY), 0.0);
    assert_eq!(t.min_intrinsic_height(empty, f64::INFINITY), 30.0);
    assert_eq!(t.max_intrinsic_height(empty, f64::INFINITY), 30.0);
}

#[test]
fn paints_with_paint_image_at_its_offset() {
    let img = image(20, 10);
    let mut object = RenderImage::new(Some(img.clone()));
    object.fit = Some(BoxFit::Contain);
    object.alignment = Alignment::TOP_LEFT;
    object.repeat = ImageRepeat::RepeatY;
    object.opacity = 0.5;
    let options = object.paint_options();
    let mut t = RenderTree::new();
    let pad = t.insert(RenderPadding::new(molt_core::EdgeInsets::ltrb(
        5.0, 6.0, 0.0, 0.0,
    )));
    let id = t.insert(object);
    t.append_child(pad, id).unwrap();
    t.layout(pad, BoxConstraints::tight(Size::new(45.0, 46.0)))
        .unwrap();
    let mut expected = Canvas::new();
    paint_image(
        &mut expected,
        Rect::from_ltwh(5.0, 6.0, 40.0, 40.0),
        &img,
        &options,
    );
    assert_eq!(t.paint(pad).unwrap().ops(), expected.finish().ops());

    // Without an image nothing is painted.
    let mut t = RenderTree::new();
    let id = t.insert(sized(None, Some(10.0), Some(10.0)));
    t.layout(id, loose(50.0, 50.0)).unwrap();
    assert!(t.paint(id).unwrap().is_empty());
}

#[test]
fn color_tints_and_rtl_flips() {
    let mut object = RenderImage::new(Some(image(2, 2)));
    assert_eq!(object.paint_options().color_filter, None);
    object.color = Some(Color::RED);
    assert_eq!(
        object.paint_options().color_filter,
        Some(ColorFilter::mode(Color::RED, BlendMode::SrcIn))
    );
    object.color_blend_mode = Some(BlendMode::Multiply);
    assert_eq!(
        object.paint_options().color_filter,
        Some(ColorFilter::mode(Color::RED, BlendMode::Multiply))
    );
    object.match_text_direction = true;
    assert!(!object.paint_options().flip_horizontally);
    object.text_direction = Some(TextDirection::Rtl);
    assert!(object.paint_options().flip_horizontally);
    object.match_text_direction = false;
    assert!(!object.paint_options().flip_horizontally);
}

#[test]
fn new_image_of_the_same_size_only_repaints() {
    let first = image(20, 10);
    let mut t = RenderTree::new();
    let id = t.insert(RenderImage::new(Some(first.clone())));
    t.layout(id, loose(100.0, 100.0)).unwrap();
    t.flush_paint(id).unwrap();

    // The same image: nothing.
    assert!(t.update_with::<RenderImage>(id, |o| o.set_image(Some(first.clone()))));
    assert!(!t.needs_layout(id) && !t.needs_paint(id));

    // Same size: paint only.
    let same_size = image(20, 10);
    assert!(t.update_with::<RenderImage>(id, |o| o.set_image(Some(same_size.clone()))));
    assert!(!t.needs_layout(id) && t.needs_paint(id));
    let list = t.flush_paint(id).unwrap();
    let DrawOp::DrawImageRect { image: drawn, .. } = &list.ops()[0] else {
        panic!("expected an image draw");
    };
    assert_eq!(drawn, &same_size);

    // A new size: layout.
    assert!(t.update_with::<RenderImage>(id, |o| o.set_image(Some(image(40, 10)))));
    assert!(t.needs_layout(id));
    assert_eq!(t.layout(id, loose(100.0, 100.0)), Ok(Size::new(40.0, 10.0)));

    // A new size with both sides fixed: paint only.
    let mut fixed = sized(Some((5, 5)), Some(30.0), Some(30.0));
    assert_eq!(fixed.set_image(Some(image(9, 3))), Dirty::Paint);
    assert_eq!(fixed.set_image(None), Dirty::Paint);
    let mut free = RenderImage::new(Some(image(5, 5)));
    assert_eq!(free.set_image(None), Dirty::Layout);
}

#[test]
fn opaque_to_hit_testing() {
    let mut t = RenderTree::new();
    let id = t.insert(sized(None, Some(10.0), Some(10.0)));
    t.layout(id, loose(50.0, 50.0)).unwrap();
    assert_eq!(t.hit_test(id, Offset::new(3.0, 3.0)).path(), [id]);
    assert!(t.hit_test(id, Offset::new(11.0, 3.0)).is_empty());
}

#[test]
fn semantics_label_from_an_annotation_parent_marks_an_image() {
    let mut t = RenderTree::new();
    let label = SemanticsProperties {
        label: Some("A cat".into()),
        ..SemanticsProperties::default()
    };
    let annotations = t.insert(RenderSemanticsAnnotations::new(label).with_container(true));
    let id = t.insert(RenderImage::new(Some(image(4, 4))));
    t.append_child(annotations, id).unwrap();
    // The root's children always get their own nodes, so put the pair
    // under a plain root.
    let root = t.insert(RenderPadding::new(molt_core::EdgeInsets::ZERO));
    t.append_child(root, annotations).unwrap();
    t.set_root(root).unwrap();
    t.layout(root, loose(50.0, 50.0)).unwrap();
    let mut owner = SemanticsOwner::new();
    assert!(t.flush_semantics(&mut owner).is_some());
    let node = owner.find_by_label("A cat").unwrap();
    let flags = owner.node(node).unwrap().flags();
    assert!(flags.contains(SemanticsFlag::IsImage), "{}", owner.debug_dump());
    assert!(
        !owner.debug_dump().contains("SemanticsNode#2"),
        "the image merged into the labelled node:\n{}",
        owner.debug_dump()
    );
}
