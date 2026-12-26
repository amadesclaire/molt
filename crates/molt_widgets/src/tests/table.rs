//! `Table` and `RenderTable`: column width algorithms against hand
//! computed widths, vertical alignment with baselines, decorations,
//! borders and right-to-left columns.

use molt_core::{Alignment, BoxConstraints, Color, Offset, Rect, Size, TextDirection};
use molt_paint::{BorderSide, BoxDecoration, DrawOp};
use molt_render::{BaselineCtx, IntrinsicCtx, LayoutCtx, RenderObject, TextBaseline};

use super::find_one;
use crate::testing::WidgetTester;
use crate::widget::{Children, RenderMut, RenderObjectWidget};
use crate::{
    Align, BuildCx, IntoWidget, Key, RenderTable, SizedBox, Table, TableBorder, TableCell,
    TableCellVerticalAlignment, TableColumnWidth as W, TableRow, Widget,
};

/// A cell with given intrinsic widths, height and baseline. It takes the
/// width it is given (its maximum when loose).
#[derive(Clone, Debug, PartialEq)]
struct Probe {
    min: f64,
    max: f64,
    height: f64,
    baseline: Option<f64>,
}

impl RenderObject for Probe {
    fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        constraints.constrain(Size::new(self.max, self.height))
    }

    fn compute_min_intrinsic_width(&self, _ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        self.min
    }

    fn compute_max_intrinsic_width(&self, _ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        self.max
    }

    fn compute_max_intrinsic_height(&self, _ctx: &mut IntrinsicCtx<'_>, _width: f64) -> f64 {
        self.height
    }

    fn compute_distance_to_actual_baseline(
        &self,
        _ctx: &BaselineCtx<'_>,
        _baseline: TextBaseline,
    ) -> Option<f64> {
        self.baseline
    }
}

impl RenderObjectWidget for Probe {
    type Render = Probe;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> Probe {
        self.clone()
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, Probe>) {
        render.layout_if(|r| r != self, |r| *r = self.clone());
    }

    fn children(&self) -> Children<'_> {
        Children::None
    }
}

fn probe(name: &'static str, min: f64, max: f64, height: f64) -> Widget {
    Probe {
        min,
        max,
        height,
        baseline: None,
    }
    .into_widget()
    .with_key(Key::value(name))
}

/// `table` at the top left, `width` wide when given.
fn place(table: Table, width: Option<f64>) -> Widget {
    Align::new(Alignment::TOP_LEFT)
        .child(SizedBox::from_options(width, None).child(table))
        .into_widget()
}

fn render(t: &WidgetTester) -> &RenderTable {
    let id = t.render_id(find_one::<Table>(t)).unwrap();
    t.owner().render_tree().object::<RenderTable>(id).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn assert_lefts(t: &WidgetTester, expected: &[f64]) {
    let lefts = render(t).column_lefts().to_vec();
    assert_eq!(lefts.len(), expected.len(), "{lefts:?}");
    assert!(
        lefts.iter().zip(expected).all(|(a, b)| close(*a, *b)),
        "{lefts:?} vs {expected:?}"
    );
}

fn rect(t: &WidgetTester, name: &'static str) -> Rect {
    t.rect(t.find_by_key(&Key::value(name))[0]).unwrap()
}

#[test]
fn fixed_and_flex_columns_share_the_width() {
    let mut t = WidgetTester::new();
    let table = Table::new([TableRow::new([
        probe("a", 10.0, 20.0, 10.0),
        probe("b", 10.0, 20.0, 10.0),
        probe("c", 10.0, 20.0, 10.0),
    ])])
    .column_width(0, W::Fixed(100.0))
    .column_width(1, W::Flex(1.0))
    .column_width(2, W::Flex(3.0));
    t.pump_widget(place(table, Some(400.0))).unwrap();
    // Flex columns start at 0; the 300 left go 1:3.
    assert_lefts(&t, &[0.0, 100.0, 175.0]);
    assert_eq!(rect(&t, "c"), Rect::from_ltwh(175.0, 0.0, 225.0, 10.0));
    assert_eq!(t.size(find_one::<Table>(&t)).unwrap(), Size::new(400.0, 10.0));
}

#[test]
fn fraction_intrinsic_and_flex_columns() {
    let mut t = WidgetTester::new();
    let table = Table::new([
        TableRow::new([
            probe("a", 5.0, 30.0, 10.0),
            probe("b", 5.0, 50.0, 10.0),
            probe("c", 0.0, 0.0, 10.0),
        ]),
        TableRow::new([
            probe("d", 5.0, 30.0, 20.0),
            probe("e", 5.0, 70.0, 20.0),
            probe("f", 0.0, 0.0, 20.0),
        ]),
    ])
    .column_width(0, W::Fraction(0.25))
    .column_width(1, W::Intrinsic(None));
    t.pump_widget(place(table, Some(400.0))).unwrap();
    // 0.25 * 400 = 100; the widest of 50 and 70; the flex column gets
    // 400 - 170 = 230.
    assert_lefts(&t, &[0.0, 100.0, 170.0]);
    assert_eq!(rect(&t, "f"), Rect::from_ltwh(170.0, 10.0, 230.0, 20.0));
    assert_eq!(render(&t).row_tops(), &[0.0, 10.0, 30.0]);
}

#[test]
fn too_wide_tables_shrink_flex_columns_toward_their_intrinsic_minimums() {
    let mut t = WidgetTester::new();
    let table = |min1: f64| {
        Table::new([TableRow::new([
            probe("a", 40.0, 150.0, 10.0),
            probe("b", min1, 100.0, 10.0),
            probe("c", 0.0, 0.0, 10.0),
        ])])
        .column_width(0, W::Intrinsic(Some(1.0)))
        .column_width(1, W::Intrinsic(Some(1.0)))
        .column_width(2, W::Fixed(50.0))
    };
    // 300 wide at the maximum intrinsic widths, 200 allowed. Each pass
    // takes half the deficit from the first flex column and half of what
    // remains from the second, leaving a quarter: in total 100 * 1/2 *
    // 4/3 = 66.667 and 100 * 1/4 * 4/3 = 33.333.
    t.pump_widget(place(table(30.0), Some(200.0))).unwrap();
    assert_lefts(&t, &[0.0, 150.0 - 200.0 / 3.0, 150.0]);
    assert!(close(rect(&t, "a").width(), 250.0 / 3.0));
    assert!(close(rect(&t, "b").width(), 200.0 / 3.0));

    // 120 allowed: the second column stops at its minimum 60 in the first
    // pass, the first at 40 in the second; the fixed column cannot give.
    // The table overflows at 150 and reports the 120 it may have.
    t.pump_widget(place(table(60.0), Some(120.0))).unwrap();
    assert_lefts(&t, &[0.0, 40.0, 100.0]);
    assert_eq!(t.size(find_one::<Table>(&t)).unwrap(), Size::new(120.0, 10.0));
}

#[test]
fn min_and_max_column_widths_and_even_growth() {
    let mut t = WidgetTester::new();
    let row = || TableRow::new([probe("a", 0.0, 80.0, 10.0), probe("b", 0.0, 80.0, 10.0)]);
    let table = Table::new([row()])
        .column_width(0, W::Max(Box::new(W::Fixed(50.0)), Box::new(W::Intrinsic(None))))
        .column_width(1, W::Min(Box::new(W::Fixed(50.0)), Box::new(W::Intrinsic(None))));
    // Loose: no flex, so the table is as wide as its columns.
    t.pump_widget(place(table, None)).unwrap();
    assert_lefts(&t, &[0.0, 80.0]);
    assert_eq!(t.size(find_one::<Table>(&t)).unwrap(), Size::new(130.0, 10.0));
    // Without flex, a minimum width larger than the columns spreads evenly.
    let table = Table::new([row()]).default_column_width(W::Fixed(50.0));
    t.pump_widget(place(table, Some(300.0))).unwrap();
    assert_lefts(&t, &[0.0, 150.0]);
}

#[test]
fn baseline_middle_and_fill_alignment() {
    let mut t = WidgetTester::new();
    let base = |name: &'static str, height: f64, baseline: f64| {
        Probe {
            min: 0.0,
            max: 0.0,
            height,
            baseline: Some(baseline),
        }
        .into_widget()
        .with_key(Key::value(name))
    };
    let table = Table::new([
        TableRow::new([
            base("a", 30.0, 20.0),
            base("b", 40.0, 10.0),
            TableCell::new(probe("c", 0.0, 0.0, 25.0))
                .vertical_alignment(TableCellVerticalAlignment::Bottom)
                .into_widget(),
        ]),
        TableRow::new([
            TableCell::new(probe("d", 0.0, 0.0, 10.0))
                .vertical_alignment(TableCellVerticalAlignment::Middle)
                .into_widget(),
            TableCell::new(probe("e", 0.0, 0.0, 30.0))
                .vertical_alignment(TableCellVerticalAlignment::Top)
                .into_widget(),
            TableCell::new(probe("f", 0.0, 0.0, 5.0))
                .vertical_alignment(TableCellVerticalAlignment::Fill)
                .into_widget(),
        ]),
    ])
    .default_column_width(W::Fixed(20.0))
    .default_vertical_alignment(TableCellVerticalAlignment::Baseline)
    .text_baseline(TextBaseline::Alphabetic);
    t.pump_widget(place(table, None)).unwrap();
    // Row 1: 20 above the baseline, 30 below (40 - 10): 50 tall.
    assert_eq!(rect(&t, "a"), Rect::from_ltwh(0.0, 0.0, 20.0, 30.0));
    assert_eq!(rect(&t, "b"), Rect::from_ltwh(20.0, 10.0, 20.0, 40.0));
    assert_eq!(rect(&t, "c"), Rect::from_ltwh(40.0, 25.0, 20.0, 25.0));
    assert_eq!(render(&t).baseline_distance(), Some(20.0));
    // Row 2: 30 tall from the top cell; the middle cell centered, the fill
    // cell stretched.
    assert_eq!(rect(&t, "d"), Rect::from_ltwh(0.0, 60.0, 20.0, 10.0));
    assert_eq!(rect(&t, "e"), Rect::from_ltwh(20.0, 50.0, 20.0, 30.0));
    assert_eq!(rect(&t, "f"), Rect::from_ltwh(40.0, 50.0, 20.0, 30.0));
    assert_eq!(render(&t).row_tops(), &[0.0, 50.0, 80.0]);
}

#[test]
fn decorations_borders_and_right_to_left_columns() {
    let mut t = WidgetTester::new();
    let green = Color::from_argb32(0xFF00_C800);
    let table = Table::new([
        TableRow::new([probe("a", 0.0, 0.0, 10.0), probe("b", 0.0, 0.0, 10.0)]),
        TableRow::new([probe("c", 0.0, 0.0, 20.0), probe("d", 0.0, 0.0, 20.0)])
            .decoration(BoxDecoration::new().with_color(green)),
    ])
    .column_width(0, W::Fixed(30.0))
    .text_direction(TextDirection::Rtl)
    .border(TableBorder::all(BorderSide::new(Color::BLACK, 2.0)));
    t.pump_widget(place(table, Some(100.0))).unwrap();
    // Right to left: the fixed first column is on the right.
    assert_lefts(&t, &[70.0, 0.0]);
    assert_eq!(rect(&t, "a"), Rect::from_ltwh(70.0, 0.0, 30.0, 10.0));
    let ops: Vec<DrawOp> = t.display_list().unwrap().ops().to_vec();
    let rects: Vec<(Rect, Color)> = ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawRect { rect, paint } => Some((*rect, paint.color)),
            _ => None,
        })
        .collect();
    assert!(
        rects.contains(&(Rect::from_ltwh(0.0, 10.0, 100.0, 20.0), green)),
        "{rects:?}"
    );
    // The inside lines, 2 wide, centered on x = 70 and y = 10.
    assert!(
        rects.contains(&(Rect::from_ltwh(69.0, 0.0, 2.0, 30.0), Color::BLACK)),
        "{rects:?}"
    );
    assert!(
        rects.contains(&(Rect::from_ltwh(0.0, 9.0, 100.0, 2.0), Color::BLACK)),
        "{rects:?}"
    );
    let _ = Offset::ZERO;
}
