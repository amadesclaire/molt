//! Tests of the intrinsic size, dry layout and baseline protocol across the
//! built-in render objects.
//!
//! - A generic sweep checks every object type with several child
//!   configurations and constraint sets: dry layout agrees with real layout,
//!   and no intrinsic or dry query touches any node's layout state.
//! - Intrinsic sizes of each object against values worked out by hand from
//!   Flutter's formulas.
//! - Baseline alignment and baseline reporting.

use molt_core::{
    Alignment, Axis, BorderRadius, BoxConstraints, BoxFit, Clip, Color, CrossAxisAlignment, EdgeInsets,
    MainAxisSize, Offset, Size, StackFit, VerticalDirection,
};
use molt_paint::{BoxDecoration, Path};

use crate::TextBaseline::{Alphabetic, Ideographic};
use crate::test_support::{TextLike, layout_snapshot};
use crate::{
    DecorationPosition, FlexParentData, LayoutError, RenderAbsorbPointer, RenderAspectRatio, RenderClipOval,
    RenderClipPath, RenderClipRRect, RenderClipRect, RenderColoredBox, RenderConstrainedBox,
    RenderConstrainedOverflowBox, RenderDecoratedBox, RenderFittedBox, RenderFlex,
    RenderFractionalTranslation, RenderFractionallySizedBox, RenderId, RenderIgnorePointer,
    RenderIndexedStack, RenderIntrinsicHeight, RenderIntrinsicWidth, RenderLimitedBox, RenderObject,
    RenderOffstage, RenderOpacity, RenderPadding, RenderPositionedBox, RenderRepaintBoundary,
    RenderRotatedBox, RenderSizedOverflowBox, RenderStack, RenderTransform, RenderTree, RenderWrap,
    StackParentData,
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// A paragraph-like leaf: `words` words `word` wide, lines `line` tall.
fn text(word: f64, words: f64, line: f64) -> TextLike {
    TextLike::new(word, words, line)
}

/// A leaf that is exactly `w` x `h` wherever the constraints allow, with no
/// baseline. Its intrinsic sizes and dry layout agree with its layout.
fn tight_box(w: f64, h: f64) -> RenderConstrainedBox {
    RenderConstrainedBox::new(BoxConstraints::tight(Size::new(w, h)))
}

fn add(t: &mut RenderTree, parent: RenderId, object: impl RenderObject) -> RenderId {
    let child = t.insert(object);
    t.append_child(parent, child).unwrap();
    child
}

fn intrinsics(t: &mut RenderTree, id: RenderId, arg: f64) -> [f64; 4] {
    [
        t.min_intrinsic_width(id, arg),
        t.max_intrinsic_width(id, arg),
        t.min_intrinsic_height(id, arg),
        t.max_intrinsic_height(id, arg),
    ]
}

fn row() -> RenderFlex {
    RenderFlex::new(Axis::Horizontal)
}

fn column() -> RenderFlex {
    RenderFlex::new(Axis::Vertical)
}

fn baseline_row() -> RenderFlex {
    let mut flex = row();
    flex.cross_axis_alignment = CrossAxisAlignment::Baseline;
    flex.main_axis_size = MainAxisSize::Min;
    flex
}

fn offset(t: &RenderTree, id: RenderId) -> Offset {
    t.offset(id).unwrap()
}

// ---------------------------------------------------------------------------
// Generic consistency sweep
// ---------------------------------------------------------------------------

/// Which parent data the children of an object get.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Data {
    None,
    Flex,
    Stack,
}

/// One object type to sweep.
struct Case {
    make: Box<dyn Fn() -> Box<dyn RenderObject>>,
    data: Data,
    /// Whether the leaves may report baselines. Off for baseline-aligned
    /// rows, whose dry layout cannot see baselines (there is no dry
    /// baseline), so it only agrees with layout when no child has one.
    baselines: bool,
}

fn case(make: impl Fn() -> Box<dyn RenderObject> + 'static) -> Case {
    Case {
        make: Box::new(make),
        data: Data::None,
        baselines: true,
    }
}

fn boxed(object: impl RenderObject) -> Box<dyn RenderObject> {
    Box::new(object)
}

fn flex_case(flex: RenderFlex) -> Case {
    let baselines = flex.cross_axis_alignment != CrossAxisAlignment::Baseline;
    Case {
        make: Box::new(move || boxed(flex)),
        data: Data::Flex,
        baselines,
    }
}

fn stack_case(make: impl Fn() -> Box<dyn RenderObject> + 'static) -> Case {
    Case {
        make: Box::new(make),
        data: Data::Stack,
        baselines: true,
    }
}

fn all_cases() -> Vec<Case> {
    let mut cases = vec![
        flex_case(row()),
        flex_case(column()),
        flex_case(baseline_row()),
        {
            let mut flex = row();
            flex.cross_axis_alignment = CrossAxisAlignment::Stretch;
            flex.main_axis_size = MainAxisSize::Min;
            flex.spacing = 4.0;
            flex_case(flex)
        },
        {
            let mut flex = column();
            flex.cross_axis_alignment = CrossAxisAlignment::End;
            flex.main_axis_alignment = molt_core::MainAxisAlignment::SpaceBetween;
            flex.vertical_direction = VerticalDirection::Up;
            flex.spacing = 3.0;
            flex_case(flex)
        },
        {
            let mut wrap = RenderWrap::new(Axis::Horizontal);
            wrap.spacing = 5.0;
            wrap.run_spacing = 2.0;
            case(move || boxed(wrap))
        },
        case(|| boxed(RenderWrap::new(Axis::Vertical))),
        stack_case(|| boxed(RenderStack::default())),
        stack_case(|| boxed(RenderStack::new(Alignment::CENTER, StackFit::Expand, Clip::None))),
        stack_case(|| {
            boxed(RenderStack::new(
                Alignment::BOTTOM_RIGHT,
                StackFit::Passthrough,
                Clip::None,
            ))
        }),
        stack_case(|| boxed(RenderIndexedStack::default())),
        stack_case(|| boxed(RenderIndexedStack::new(RenderStack::default(), Some(2)))),
        case(|| boxed(RenderPositionedBox::center())),
        case(|| boxed(RenderPositionedBox::new(Alignment::TOP_RIGHT).with_factors(Some(2.0), Some(0.5)))),
        case(|| boxed(RenderLimitedBox::new(50.0, 30.0))),
        case(|| boxed(RenderAspectRatio::new(2.0))),
        case(|| boxed(RenderAspectRatio::new(0.5))),
        case(|| boxed(RenderFractionallySizedBox::new(Some(0.5), None))),
        case(|| boxed(RenderFractionallySizedBox::new(Some(0.5), Some(1.5)))),
        case(|| boxed(RenderConstrainedOverflowBox::new().with_width(Some(10.0), Some(200.0)))),
        case(|| boxed(RenderSizedOverflowBox::new(Size::new(30.0, 20.0)))),
        case(|| boxed(RenderOffstage::new(true))),
        case(|| boxed(RenderOffstage::new(false))),
        case(|| {
            boxed(RenderDecoratedBox::new(
                BoxDecoration::new().with_color(Color::RED),
                DecorationPosition::Background,
            ))
        }),
        case(|| boxed(RenderClipRect::new(Clip::HardEdge))),
        case(|| boxed(RenderClipRRect::new(BorderRadius::circular(4.0), Clip::AntiAlias))),
        case(|| boxed(RenderClipOval::new(Clip::AntiAlias))),
        case(|| boxed(RenderClipPath::new(|_| Path::new(), Clip::AntiAlias))),
        case(|| boxed(RenderOpacity::new(0.5))),
        case(|| boxed(RenderIgnorePointer::new(true))),
        case(|| boxed(RenderAbsorbPointer::new(true))),
        case(|| boxed(RenderTransform::new(molt_core::Affine::scale(2.0, 3.0)))),
        case(|| boxed(RenderFractionalTranslation::new(Offset::new(0.5, -1.0)))),
        case(|| boxed(RenderRotatedBox::new(1))),
        case(|| boxed(RenderRotatedBox::new(2))),
        case(|| boxed(RenderPadding::new(EdgeInsets::ltrb(1.0, 2.0, 3.0, 4.0)))),
        case(|| {
            boxed(RenderConstrainedBox::new(BoxConstraints::new(
                20.0, 60.0, 0.0, 25.0,
            )))
        }),
        case(|| boxed(RenderColoredBox::new(Color::BLUE))),
        case(|| boxed(RenderRepaintBoundary::new())),
        case(|| boxed(RenderIntrinsicWidth::new(None, None))),
        case(|| boxed(RenderIntrinsicHeight::new())),
    ];
    for fit in [
        BoxFit::Fill,
        BoxFit::Contain,
        BoxFit::Cover,
        BoxFit::FitWidth,
        BoxFit::FitHeight,
        BoxFit::None,
        BoxFit::ScaleDown,
    ] {
        cases.push(case(move || {
            boxed(RenderFittedBox::new(fit, Alignment::CENTER, Clip::None))
        }));
    }
    cases
}

/// Gives `parent` the children of configuration `config`.
fn populate(t: &mut RenderTree, parent: RenderId, config: usize, data: Data, baselines: bool) {
    let bl = |leaf: TextLike, b: f64| if baselines { leaf.with_baseline(b) } else { leaf };
    match config {
        0 => {}
        1 => {
            add(t, parent, bl(text(10.0, 10.0, 5.0), 4.0));
        }
        _ => {
            let a = add(t, parent, bl(text(10.0, 6.0, 5.0), 4.0));
            let b = add(t, parent, tight_box(30.0, 8.0));
            let c = add(t, parent, RenderPadding::new(EdgeInsets::all(2.0)));
            add(t, c, bl(text(7.0, 4.0, 3.0), 2.0));
            let d = add(t, parent, bl(text(10.0, 3.0, 4.0), 3.0));
            match data {
                Data::None => {}
                Data::Flex => {
                    t.set_parent_data(b, FlexParentData::tight(1.0));
                    t.set_parent_data(c, FlexParentData::loose(2.0));
                    t.set_parent_data(d, FlexParentData::tight(1.0));
                }
                Data::Stack => {
                    t.set_parent_data(
                        c,
                        StackParentData {
                            left: Some(3.0),
                            top: Some(4.0),
                            ..StackParentData::default()
                        },
                    );
                    t.set_parent_data(
                        d,
                        StackParentData {
                            left: Some(1.0),
                            right: Some(2.0),
                            ..StackParentData::default()
                        },
                    );
                }
            }
            let _ = a;
        }
    }
}

/// Every intrinsic query and a dry layout, which must leave layout alone.
fn query_everything(t: &mut RenderTree, root: RenderId, constraints: BoxConstraints) {
    let before = layout_snapshot(t);
    t.dry_layout(root, constraints);
    for arg in [0.0, 25.0, 100.0, f64::INFINITY] {
        intrinsics(t, root, arg);
    }
    assert_eq!(layout_snapshot(t), before, "a query changed layout state");
}

/// Counts of compared and skipped constraint sets.
#[derive(Debug, Default)]
struct Tally {
    compared: usize,
    skipped: usize,
}

/// Checks dry layout against real layout for `root` under each constraint
/// set, and that queries before and after layout leave layout state alone.
/// Constraint sets the object cannot lay out (Flutter asserts on them, molt
/// reports a [`LayoutError`]) are skipped.
fn check(t: &mut RenderTree, root: RenderId, label: &str, tally: &mut Tally) {
    let constraints = [
        BoxConstraints::UNBOUNDED,
        BoxConstraints::loose(Size::new(45.0, 100.0)),
        BoxConstraints::tight(Size::new(70.0, 30.0)),
        BoxConstraints::new(20.0, 200.0, 0.0, 12.0),
        BoxConstraints::new(0.0, 15.0, 40.0, f64::INFINITY),
        BoxConstraints::new(0.0, f64::INFINITY, 0.0, 50.0),
        BoxConstraints::loose(Size::new(150.0, 150.0)),
        BoxConstraints::loose(Size::ZERO),
    ];
    for c in constraints {
        query_everything(t, root, c);
        let dry = t.dry_layout(root, c);
        match t.layout(root, c) {
            Ok(size) => {
                assert_eq!(size, dry, "{label}: dry and real layout disagree for {c:?}");
                tally.compared += 1;
            }
            Err(LayoutError::ConstraintsNotNormalized { .. }) => {
                assert_eq!(t.size(root), Some(dry), "{label}: {c:?}");
                tally.compared += 1;
            }
            Err(_) => tally.skipped += 1,
        }
        query_everything(t, root, c);
    }
}

#[test]
fn dry_layout_matches_layout_and_queries_leave_layout_alone() {
    let mut tally = Tally::default();
    for (index, case) in all_cases().into_iter().enumerate() {
        for config in 0..3 {
            let mut t = RenderTree::new();
            let object = t.insert_boxed((case.make)());
            let label = format!("case {index} {:?} config {config}", t.debug_dump(object));
            populate(&mut t, object, config, case.data, case.baselines);
            check(&mut t, object, &label, &mut tally);
            // The same object nested under padding, laid out from outside.
            let outer = t.insert(RenderPadding::new(EdgeInsets::symmetric(3.0, 1.0)));
            t.append_child(outer, object).unwrap();
            check(&mut t, outer, &format!("{label} in padding"), &mut tally);
        }
    }
    // Only constraint sets an object cannot handle are skipped.
    assert!(tally.compared > 8 * tally.skipped, "too many skipped: {tally:?}");
}

// ---------------------------------------------------------------------------
// Hand-computed intrinsic sizes
// ---------------------------------------------------------------------------

// Leaves used below, with their intrinsic sizes:
//
// - `a` = text(10, 6, 5): min width 10, max width 60, height at width w is
//   ceil(6 / clamp(floor(w / 10), 1, 6)) * 5.
// - `b` = text(5, 4, 2): min width 5, max width 20.
// - `c` = tight_box(30, 8): 30 wide, 8 tall, whatever is asked.
// - `d` = text(10, 3, 4): min width 10, max width 30.

/// A row `a, b (flex 2), c, d (flex 1)` with spacing 4.
fn flex_row_tree(t: &mut RenderTree) -> RenderId {
    let mut flex = row();
    flex.spacing = 4.0;
    let f = t.insert(flex);
    add(t, f, text(10.0, 6.0, 5.0));
    let b = add(t, f, text(5.0, 4.0, 2.0));
    add(t, f, tight_box(30.0, 8.0));
    let d = add(t, f, text(10.0, 3.0, 4.0));
    t.set_parent_data(b, FlexParentData::tight(2.0));
    t.set_parent_data(d, FlexParentData::loose(1.0));
    f
}

#[test]
fn flex_main_axis_intrinsics_use_the_max_flex_fraction() {
    let mut t = RenderTree::new();
    let f = flex_row_tree(&mut t);
    // Inflexible: 3 gaps of 4, a and c. Flexible fractions: b 5/2, d 10/1,
    // so 10 per flex over 3 flex.
    assert_eq!(t.min_intrinsic_width(f, 100.0), 12.0 + 10.0 + 30.0 + 10.0 * 3.0);
    // Max widths: b 20/2 = 10, d 30/1 = 30, so 30 per flex.
    assert_eq!(t.max_intrinsic_width(f, 100.0), 12.0 + 60.0 + 30.0 + 30.0 * 3.0);
}

#[test]
fn flex_cross_axis_intrinsics_use_the_main_size_children_would_get() {
    let mut t = RenderTree::new();
    let f = flex_row_tree(&mut t);
    // Width 130: a takes its max width 60 (height 5), c 30 (8). 130 - 12 -
    // 90 = 28 free, 28/3 per flex: b gets 18.67 (3 words a line, 2 lines of
    // 2 = 4) and d the rest, 9.33 (1 word a line, 3 lines of 4 = 12).
    assert_eq!(t.min_intrinsic_height(f, 130.0), 12.0);
    assert_eq!(t.max_intrinsic_height(f, 130.0), 12.0);
    // Width 200: 98 free, b 65.3 (1 line, 2), d 32.7 (1 line, 4): c's 8 wins.
    assert_eq!(t.min_intrinsic_height(f, 200.0), 8.0);
    // Unbounded width: nothing flexes, every child at its max width.
    assert_eq!(t.max_intrinsic_height(f, f64::INFINITY), 8.0);
}

#[test]
fn column_intrinsics() {
    let mut t = RenderTree::new();
    let f = t.insert(column());
    add(&mut t, f, text(10.0, 6.0, 5.0));
    add(&mut t, f, tight_box(30.0, 8.0));
    // Cross axis: a at its max height 5 is at least 10 wide, c is 30.
    assert_eq!(t.min_intrinsic_width(f, f64::INFINITY), 30.0);
    // a's max width 60 at height 5.
    assert_eq!(t.max_intrinsic_width(f, f64::INFINITY), 60.0);
    // Main axis: a at width 25 is 3 lines of 5, plus c's 8.
    assert_eq!(t.min_intrinsic_height(f, 25.0), 23.0);
    assert_eq!(t.max_intrinsic_height(f, 25.0), 23.0);
    let empty = t.insert(column());
    assert_eq!(intrinsics(&mut t, empty, 10.0), [0.0; 4]);
}

#[test]
fn wrap_intrinsics() {
    let mut t = RenderTree::new();
    let mut wrap = RenderWrap::new(Axis::Horizontal);
    wrap.spacing = 5.0;
    wrap.run_spacing = 3.0;
    let w = t.insert(wrap);
    for (cw, ch) in [(30.0, 10.0), (40.0, 20.0), (50.0, 5.0)] {
        add(&mut t, w, tight_box(cw, ch));
    }
    // The widest child, and the sum without the spacing, as in Flutter.
    assert_eq!(t.min_intrinsic_width(w, 100.0), 50.0);
    assert_eq!(t.max_intrinsic_width(w, 100.0), 120.0);
    // Width 80: 30 + 5 + 40 fit, 50 starts a second run: 20 + 3 + 5.
    assert_eq!(t.min_intrinsic_height(w, 80.0), 28.0);
    assert_eq!(t.max_intrinsic_height(w, 80.0), 28.0);
    assert_eq!(t.max_intrinsic_height(w, 1000.0), 20.0);

    let v = t.insert(RenderWrap::new(Axis::Vertical));
    for (cw, ch) in [(30.0, 10.0), (40.0, 20.0), (50.0, 5.0)] {
        add(&mut t, v, tight_box(cw, ch));
    }
    assert_eq!(t.min_intrinsic_height(v, 100.0), 20.0);
    assert_eq!(t.max_intrinsic_height(v, 100.0), 35.0);
    // Height 25: 10 then 20 does not fit (30), 20 + 5 does: runs 30 | 50.
    assert_eq!(t.min_intrinsic_width(v, 25.0), 30.0 + 50.0);
}

/// A stack with non-positioned `a` and `c` and a huge positioned child.
fn stack_tree(t: &mut RenderTree, object: impl RenderObject) -> RenderId {
    let s = t.insert(object);
    add(t, s, text(10.0, 6.0, 5.0));
    add(t, s, tight_box(30.0, 8.0));
    let p = add(t, s, tight_box(500.0, 500.0));
    t.set_parent_data(
        p,
        StackParentData {
            left: Some(0.0),
            ..StackParentData::default()
        },
    );
    s
}

#[test]
fn stack_intrinsics_are_the_largest_non_positioned_child() {
    let mut t = RenderTree::new();
    for s in [
        stack_tree(&mut t, RenderStack::default()),
        stack_tree(&mut t, RenderIndexedStack::new(RenderStack::default(), Some(2))),
    ] {
        // At width 25 `a` is 3 lines of 5.
        assert_eq!(intrinsics(&mut t, s, 25.0), [30.0, 60.0, 15.0, 15.0]);
    }
}

/// `object` with the child `a` = text(10, 6, 5), asked at 25: the child's
/// own answers are [10, 60, 15, 15].
fn single(object: impl RenderObject, arg: f64) -> [f64; 4] {
    let mut t = RenderTree::new();
    let id = t.insert(object);
    add(&mut t, id, text(10.0, 6.0, 5.0));
    intrinsics(&mut t, id, arg)
}

#[test]
fn proxies_report_the_childs_intrinsics() {
    let child = [10.0, 60.0, 15.0, 15.0];
    assert_eq!(single(RenderLimitedBox::new(5.0, 5.0), 25.0), child);
    assert_eq!(
        single(
            RenderConstrainedOverflowBox::new().with_width(Some(1.0), Some(2.0)),
            25.0
        ),
        child
    );
    assert_eq!(single(RenderOffstage::new(false), 25.0), child);
    assert_eq!(
        single(
            RenderDecoratedBox::new(BoxDecoration::new(), DecorationPosition::Foreground),
            25.0
        ),
        child
    );
    assert_eq!(single(RenderClipRect::new(Clip::HardEdge), 25.0), child);
    assert_eq!(
        single(RenderClipRRect::new(BorderRadius::ZERO, Clip::HardEdge), 25.0),
        child
    );
    assert_eq!(single(RenderClipOval::new(Clip::HardEdge), 25.0), child);
    assert_eq!(
        single(RenderClipPath::new(|_| Path::new(), Clip::HardEdge), 25.0),
        child
    );
    assert_eq!(single(RenderOpacity::new(0.0), 25.0), child);
    assert_eq!(single(RenderIgnorePointer::new(true), 25.0), child);
    assert_eq!(single(RenderAbsorbPointer::new(false), 25.0), child);
    assert_eq!(
        single(RenderTransform::new(molt_core::Affine::scale(3.0, 3.0)), 25.0),
        child
    );
    assert_eq!(
        single(RenderFractionalTranslation::new(Offset::new(1.0, 1.0)), 25.0),
        child
    );
    assert_eq!(single(RenderRotatedBox::new(2), 25.0), child);
    assert_eq!(single(RenderRotatedBox::new(-4), 25.0), child);
    // Flutter's fitted box keeps the proxy intrinsics: the child's, unscaled.
    assert_eq!(single(RenderFittedBox::default(), 25.0), child);
}

#[test]
fn rotated_box_swaps_intrinsics_for_odd_turns() {
    // Width at height 25 is the child's height at width 25, and so on.
    assert_eq!(single(RenderRotatedBox::new(1), 25.0), [15.0, 15.0, 10.0, 60.0]);
    assert_eq!(single(RenderRotatedBox::new(-1), 25.0), [15.0, 15.0, 10.0, 60.0]);
    let mut t = RenderTree::new();
    let lone = t.insert(RenderRotatedBox::new(1));
    assert_eq!(intrinsics(&mut t, lone, 25.0), [0.0; 4]);
}

#[test]
fn positioned_box_intrinsics_apply_the_factors() {
    assert_eq!(
        single(RenderPositionedBox::center(), 25.0),
        [10.0, 60.0, 15.0, 15.0]
    );
    assert_eq!(
        single(
            RenderPositionedBox::center().with_factors(Some(2.0), Some(0.5)),
            25.0
        ),
        [20.0, 120.0, 7.5, 7.5]
    );
}

#[test]
fn aspect_ratio_intrinsics() {
    let ratio = RenderAspectRatio::new(2.0);
    // A finite argument answers through the ratio, child or not.
    assert_eq!(single(ratio, 10.0), [20.0, 20.0, 5.0, 5.0]);
    let mut t = RenderTree::new();
    let lone = t.insert(ratio);
    assert_eq!(intrinsics(&mut t, lone, 30.0), [60.0, 60.0, 15.0, 15.0]);
    // An infinite one asks the child: 10 and 60 wide, one line of 5.
    assert_eq!(single(ratio, f64::INFINITY), [10.0, 60.0, 5.0, 5.0]);
    assert_eq!(intrinsics(&mut t, lone, f64::INFINITY), [0.0; 4]);
}

#[test]
fn fractionally_sized_box_intrinsics_scale_by_the_factors() {
    let fractional = RenderFractionallySizedBox::new(Some(0.5), Some(2.0));
    // Widths: the child at height 10 * 2, divided by 0.5. Heights: the
    // child at width 50 * 0.5 (3 lines of 5), divided by 2.
    assert_eq!(single(fractional, 10.0)[..2], [20.0, 120.0]);
    assert_eq!(single(fractional, 50.0)[2..], [7.5, 7.5]);
    // Without factors the child's answers pass through.
    assert_eq!(
        single(RenderFractionallySizedBox::new(None, None), 25.0),
        [10.0, 60.0, 15.0, 15.0]
    );
    // A zero factor over a zero answer is zero, not NaN.
    let mut t = RenderTree::new();
    let lone = t.insert(RenderFractionallySizedBox::new(Some(0.0), Some(0.0)));
    assert_eq!(intrinsics(&mut t, lone, 25.0), [0.0; 4]);
}

#[test]
fn sized_overflow_box_intrinsics_are_the_requested_size() {
    let sized = RenderSizedOverflowBox::new(Size::new(30.0, 20.0));
    assert_eq!(single(sized, 25.0), [30.0, 30.0, 20.0, 20.0]);
    let mut t = RenderTree::new();
    let lone = t.insert(sized);
    assert_eq!(intrinsics(&mut t, lone, 25.0), [30.0, 30.0, 20.0, 20.0]);
}

#[test]
fn offstage_intrinsics_and_dry_layout_are_zero() {
    assert_eq!(single(RenderOffstage::new(true), 25.0), [0.0; 4]);
    let mut t = RenderTree::new();
    let o = t.insert(RenderOffstage::new(true));
    add(&mut t, o, text(10.0, 6.0, 5.0).with_baseline(4.0));
    let c = BoxConstraints::new(3.0, 100.0, 4.0, 100.0);
    assert_eq!(t.dry_layout(o, c), Size::new(3.0, 4.0));
    t.layout(o, c).unwrap();
    assert_eq!(t.distance_to_baseline(o, Alphabetic), None);
    t.update::<RenderOffstage>(o, |o| o.offstage = false);
    t.layout(o, c).unwrap();
    assert_eq!(t.distance_to_baseline(o, Alphabetic), Some(4.0));
}

#[test]
fn fitted_box_dry_layout_shares_the_size_computation() {
    let mut t = RenderTree::new();
    let f = t.insert(RenderFittedBox::new(
        BoxFit::ScaleDown,
        Alignment::CENTER,
        Clip::None,
    ));
    add(&mut t, f, tight_box(200.0, 100.0));
    let loose = BoxConstraints::loose(Size::new(100.0, 100.0));
    assert_eq!(t.dry_layout(f, loose), Size::new(100.0, 50.0));
    assert_eq!(
        t.dry_layout(f, BoxConstraints::new(150.0, 300.0, 0.0, 300.0)),
        Size::new(200.0, 100.0)
    );
}

// ---------------------------------------------------------------------------
// Baselines
// ---------------------------------------------------------------------------

/// `t1` is 20 x 20 with its baseline 15 down (ascent 15, descent 5), `t2`
/// is 30 x 16 with its baseline 4 down (ascent 4, descent 12).
fn t1() -> TextLike {
    text(10.0, 2.0, 20.0).with_baseline(15.0)
}

fn t2() -> TextLike {
    text(10.0, 3.0, 16.0).with_baseline(4.0)
}

#[test]
fn row_aligns_children_on_their_baselines() {
    let mut t = RenderTree::new();
    let r = t.insert(baseline_row());
    let a = add(&mut t, r, t1());
    let b = add(&mut t, r, t2());
    let loose = BoxConstraints::loose(Size::new(200.0, 100.0));
    // Max ascent 15 plus max descent 12 is taller than either child.
    assert_eq!(t.layout(r, loose), Ok(Size::new(50.0, 27.0)));
    assert_eq!(offset(&t, a), Offset::new(0.0, 0.0));
    assert_eq!(offset(&t, b), Offset::new(20.0, 11.0));
    assert_eq!(t.distance_to_baseline(r, Alphabetic), Some(15.0));
    // The choice of baseline is passed down; these leaves report the same
    // distance for both.
    t.update::<RenderFlex>(r, |f| f.text_baseline = Some(Ideographic));
    assert_eq!(t.layout(r, loose), Ok(Size::new(50.0, 27.0)));
    assert_eq!(offset(&t, b), Offset::new(20.0, 11.0));

    // Dry layout has no baselines to read and sizes as start alignment.
    assert_eq!(t.dry_layout(r, loose), Size::new(50.0, 20.0));
    // So do the intrinsic heights.
    assert_eq!(t.max_intrinsic_height(r, 200.0), 20.0);
}

#[test]
fn a_child_without_a_baseline_goes_to_the_top() {
    let mut t = RenderTree::new();
    let r = t.insert(baseline_row());
    let a = add(&mut t, r, t1());
    let plain = add(&mut t, r, tight_box(10.0, 40.0));
    let b = add(&mut t, r, t2());
    let loose = BoxConstraints::loose(Size::new(200.0, 100.0));
    assert_eq!(t.layout(r, loose), Ok(Size::new(60.0, 40.0)));
    assert_eq!(offset(&t, a), Offset::new(0.0, 0.0));
    assert_eq!(offset(&t, plain), Offset::new(20.0, 0.0));
    assert_eq!(offset(&t, b), Offset::new(30.0, 11.0));
    // Even when the cross axis runs upward, as in Flutter.
    t.update::<RenderFlex>(r, |f| f.vertical_direction = VerticalDirection::Up);
    t.layout(r, loose).unwrap();
    assert_eq!(offset(&t, plain), Offset::new(20.0, 0.0));
    assert_eq!(offset(&t, b), Offset::new(30.0, 11.0));

    // No child has a baseline: the row is as tall as its tallest child and
    // reports none.
    let only_plain = t.insert(baseline_row());
    let p = add(&mut t, only_plain, tight_box(10.0, 40.0));
    add(&mut t, only_plain, tight_box(10.0, 20.0));
    assert_eq!(t.layout(only_plain, loose), Ok(Size::new(20.0, 40.0)));
    assert_eq!(offset(&t, p), Offset::ZERO);
    assert_eq!(t.distance_to_baseline(only_plain, Alphabetic), None);
}

#[test]
fn flexible_children_are_baseline_aligned_too() {
    let mut t = RenderTree::new();
    let r = t.insert(baseline_row());
    let a = add(&mut t, r, t1());
    let b = add(&mut t, r, t2());
    t.set_parent_data(b, FlexParentData::loose(1.0));
    let loose = BoxConstraints::loose(Size::new(200.0, 100.0));
    assert_eq!(t.layout(r, loose), Ok(Size::new(50.0, 27.0)));
    assert_eq!(offset(&t, a), Offset::ZERO);
    assert_eq!(offset(&t, b), Offset::new(20.0, 11.0));
}

#[test]
fn vertical_flex_ignores_baseline_alignment() {
    let mut t = RenderTree::new();
    let mut flex = column();
    flex.cross_axis_alignment = CrossAxisAlignment::Baseline;
    flex.text_direction = molt_core::TextDirection::Rtl;
    let c = t.insert(flex);
    let a = add(&mut t, c, t1());
    let b = add(&mut t, c, t2());
    assert_eq!(
        t.layout(c, BoxConstraints::loose(Size::new(100.0, 100.0))),
        Ok(Size::new(30.0, 100.0))
    );
    // Offset zero on the cross axis, even right to left, as in Flutter.
    assert_eq!(offset(&t, a), Offset::new(0.0, 0.0));
    assert_eq!(offset(&t, b), Offset::new(0.0, 20.0));
}

#[test]
fn nested_rows_align_on_the_inner_rows_baseline() {
    let mut t = RenderTree::new();
    let outer = t.insert(baseline_row());
    let inner = add(&mut t, outer, baseline_row());
    let a = add(&mut t, inner, t1());
    let b = add(&mut t, inner, t2());
    // 10 x 30 with its baseline 25 down.
    let tall = add(&mut t, outer, text(10.0, 1.0, 30.0).with_baseline(25.0));
    let loose = BoxConstraints::loose(Size::new(200.0, 100.0));
    // Inner row: 50 x 27, baseline 15. Outer: ascents 15 and 25, descents
    // 12 and 5, so 37 tall with the shared baseline 25 down.
    assert_eq!(t.layout(outer, loose), Ok(Size::new(60.0, 37.0)));
    assert_eq!(offset(&t, inner), Offset::new(0.0, 10.0));
    assert_eq!(offset(&t, tall), Offset::new(50.0, 0.0));
    assert_eq!(offset(&t, a), Offset::ZERO);
    assert_eq!(offset(&t, b), Offset::new(20.0, 11.0));
    assert_eq!(t.distance_to_baseline(inner, Alphabetic), Some(15.0));
    assert_eq!(t.distance_to_baseline(outer, Alphabetic), Some(25.0));
}

#[test]
fn row_inside_padding_reports_the_shifted_baseline() {
    let mut t = RenderTree::new();
    let pad = t.insert(RenderPadding::new(EdgeInsets::ltrb(3.0, 7.0, 0.0, 0.0)));
    let r = add(&mut t, pad, baseline_row());
    add(&mut t, r, t1());
    add(&mut t, r, t2());
    t.layout(pad, BoxConstraints::loose(Size::new(200.0, 100.0)))
        .unwrap();
    assert_eq!(t.distance_to_baseline(r, Alphabetic), Some(15.0));
    assert_eq!(t.distance_to_baseline(pad, Alphabetic), Some(22.0));
}

#[test]
fn row_reports_its_highest_baseline_without_baseline_alignment() {
    let mut t = RenderTree::new();
    let mut flex = row();
    flex.cross_axis_alignment = CrossAxisAlignment::End;
    let r = t.insert(flex);
    add(&mut t, r, t1());
    add(&mut t, r, t2());
    t.layout(r, BoxConstraints::loose(Size::new(200.0, 100.0)))
        .unwrap();
    // 20 tall: t1 at 0 (baseline 15), t2 at 4 (baseline 8).
    assert_eq!(t.distance_to_baseline(r, Alphabetic), Some(8.0));
}

#[test]
fn column_reports_its_first_baseline() {
    let mut t = RenderTree::new();
    let mut flex = column();
    flex.cross_axis_alignment = CrossAxisAlignment::Start;
    let c = t.insert(flex);
    add(&mut t, c, tight_box(10.0, 8.0));
    add(&mut t, c, t2());
    add(&mut t, c, t1());
    t.layout(c, BoxConstraints::loose(Size::new(100.0, 100.0)))
        .unwrap();
    // The box has none; t2 at 8 has one 4 down. t1, higher up its own box
    // but lower in the column, is not the first.
    assert_eq!(t.distance_to_baseline(c, Alphabetic), Some(12.0));
}

#[test]
fn wrap_reports_its_highest_baseline() {
    let mut t = RenderTree::new();
    let mut wrap = RenderWrap::new(Axis::Horizontal);
    wrap.cross_axis_alignment = crate::WrapCrossAlignment::End;
    let w = t.insert(wrap);
    add(&mut t, w, t1());
    add(&mut t, w, t2());
    t.layout(w, BoxConstraints::loose(Size::new(200.0, 100.0)))
        .unwrap();
    // One run 20 tall, end aligned: t1 at 0 (15), t2 at 4 (8).
    assert_eq!(t.distance_to_baseline(w, Alphabetic), Some(8.0));
}

#[test]
fn stack_reports_its_highest_baseline_and_indexed_stack_its_shown_child() {
    let mut t = RenderTree::new();
    let s = t.insert(RenderStack::default());
    add(&mut t, s, t1());
    let p = add(&mut t, s, t2());
    t.set_parent_data(
        p,
        StackParentData {
            top: Some(3.0),
            ..StackParentData::default()
        },
    );
    let loose = BoxConstraints::loose(Size::new(100.0, 100.0));
    t.layout(s, loose).unwrap();
    // t1 at 0 has 15, t2 at 3 has 7.
    assert_eq!(t.distance_to_baseline(s, Alphabetic), Some(7.0));

    let i = t.insert(RenderIndexedStack::default());
    add(&mut t, i, t1());
    let q = add(&mut t, i, t2());
    t.set_parent_data(
        q,
        StackParentData {
            top: Some(3.0),
            ..StackParentData::default()
        },
    );
    t.layout(i, loose).unwrap();
    assert_eq!(t.distance_to_baseline(i, Alphabetic), Some(15.0));
    t.update::<RenderIndexedStack>(i, |o| o.index = Some(1));
    t.layout(i, loose).unwrap();
    assert_eq!(t.distance_to_baseline(i, Alphabetic), Some(7.0));
    t.update::<RenderIndexedStack>(i, |o| o.index = None);
    t.layout(i, loose).unwrap();
    assert_eq!(t.distance_to_baseline(i, Alphabetic), None);
}

#[test]
fn shifted_boxes_add_the_child_offset_to_its_baseline() {
    let loose = BoxConstraints::loose(Size::new(100.0, 100.0));
    let cases: Vec<(Box<dyn RenderObject>, f64)> = vec![
        // Centered: a 20 x 20 child at (40, 40).
        (boxed(RenderPositionedBox::center()), 55.0),
        // A tight 200 x 200 child, centered on the 100 x 100 box.
        (
            boxed(RenderFractionallySizedBox::new(Some(2.0), Some(2.0))),
            -35.0,
        ),
        (
            boxed(RenderConstrainedOverflowBox::new().with_alignment(Alignment::BOTTOM_CENTER)),
            95.0,
        ),
        // 30 x 10 box, child 20 x 20 centered: at (5, -5).
        (boxed(RenderSizedOverflowBox::new(Size::new(30.0, 10.0))), 10.0),
        // Proxies: the child at zero.
        (boxed(RenderLimitedBox::new(10.0, 10.0)), 15.0),
        (boxed(RenderOpacity::new(0.5)), 15.0),
        (
            boxed(RenderTransform::new(molt_core::Affine::scale(2.0, 2.0))),
            15.0,
        ),
        (boxed(RenderFittedBox::default()), 15.0),
        (boxed(RenderRotatedBox::new(4)), 15.0),
    ];
    for (object, expected) in cases {
        let mut t = RenderTree::new();
        let id = t.insert_boxed(object);
        add(&mut t, id, t1());
        t.layout(id, loose).unwrap();
        assert_eq!(
            t.distance_to_baseline(id, Alphabetic),
            Some(expected),
            "{}",
            t.debug_dump(id)
        );
    }
    // The aspect ratio gives its child tight constraints at zero.
    let mut t = RenderTree::new();
    let ratio = t.insert(RenderAspectRatio::new(2.0));
    add(&mut t, ratio, t1());
    t.layout(ratio, loose).unwrap();
    assert_eq!(t.distance_to_baseline(ratio, Alphabetic), Some(15.0));
}

#[test]
fn rotated_box_has_no_baseline_when_rotated() {
    let mut t = RenderTree::new();
    for turns in [1, 2, 3, -1] {
        let r = t.insert(RenderRotatedBox::new(turns));
        add(&mut t, r, t1());
        t.layout(r, BoxConstraints::loose(Size::new(100.0, 100.0)))
            .unwrap();
        assert_eq!(t.distance_to_baseline(r, Alphabetic), None, "{turns}");
    }
}

// ---------------------------------------------------------------------------
// Intrinsic width around a stretched column
// ---------------------------------------------------------------------------

#[test]
fn intrinsic_width_makes_a_stretched_column_as_wide_as_its_widest_child() {
    let mut t = RenderTree::new();
    let iw = t.insert(RenderIntrinsicWidth::new(None, None));
    let mut flex = column();
    flex.cross_axis_alignment = CrossAxisAlignment::Stretch;
    flex.main_axis_size = MainAxisSize::Min;
    let col = add(&mut t, iw, flex);
    let narrow = add(&mut t, col, text(10.0, 3.0, 5.0));
    let wide = add(&mut t, col, text(10.0, 8.0, 5.0));
    let boxy = add(&mut t, col, tight_box(50.0, 6.0));
    let loose = BoxConstraints::loose(Size::new(300.0, 300.0));
    // Without the intrinsic width, stretch makes everything 300 wide.
    assert_eq!(t.layout(iw, loose), Ok(Size::new(80.0, 16.0)));
    for child in [narrow, wide, boxy] {
        assert_eq!(t.size(child).map(|s| s.width), Some(80.0));
    }
    assert_eq!(t.size(narrow), Some(Size::new(80.0, 5.0)));
    assert_eq!(t.size(col), Some(Size::new(80.0, 16.0)));
    assert_eq!(t.dry_layout(iw, loose), Size::new(80.0, 16.0));
}
