//! [`Table`] and [`RenderTable`]: Flutter's `widgets/table.dart` and
//! `rendering/table.dart`.
//!
//! The table lays its cells out in rows and columns. Column widths come
//! from [`TableColumnWidth`]s (per column, or the default, a flex of 1),
//! computed as Flutter's `_computeColumnWidths` does: every column starts
//! at its maximum intrinsic width; with flex columns and room left (the
//! maximum width, or the minimum when unbounded), flex columns grow to
//! their share of the width the other columns leave; without flex columns
//! a table narrower than the minimum width spreads the difference evenly;
//! a table wider than the maximum shrinks its flex columns toward their
//! minimum intrinsic widths in proportion to their flex, then every column
//! toward its minimum evenly.
//!
//! Each row is as tall as its tallest cell; cells align vertically in their
//! row by [`TableCellVerticalAlignment`] (per cell with [`TableCell`], or
//! the table's default). Baseline cells line their baselines up; the
//! table's baseline is the first row's.

use std::collections::HashMap;
use std::fmt;

use molt_core::{BoxConstraints, Offset, Rect, Size, TextDirection};
use molt_paint::{Border, BorderSide, BoxDecoration, Paint};
use molt_render::{BaselineCtx, IntrinsicCtx, LayoutCtx, PaintCtx, RenderId, RenderObject, TextBaseline};

use crate::context::BuildCx;
use crate::text::Directionality;
use crate::widget::{Children, IntoWidget, ParentDataWidget, RenderMut, RenderObjectWidget, Widget};

/// How wide a column is. Flutter's `TableColumnWidth` subclasses.
#[derive(Clone, Debug, PartialEq)]
pub enum TableColumnWidth {
    /// A fixed width. Flutter's `FixedColumnWidth`.
    Fixed(f64),
    /// A share of the room left by the other columns. Flutter's
    /// `FlexColumnWidth`.
    Flex(f64),
    /// The widest cell's intrinsic width, optionally also flexing.
    /// Flutter's `IntrinsicColumnWidth`.
    Intrinsic(Option<f64>),
    /// A fraction of the table's maximum width. Flutter's
    /// `FractionColumnWidth`.
    Fraction(f64),
    /// The smaller of two widths. Flutter's `MinColumnWidth`.
    Min(Box<TableColumnWidth>, Box<TableColumnWidth>),
    /// The larger of two widths. Flutter's `MaxColumnWidth`.
    Max(Box<TableColumnWidth>, Box<TableColumnWidth>),
}

/// Which intrinsic width of a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Intrinsic {
    Min,
    Max,
}

/// Reads a cell's intrinsic width (at infinite height).
type CellIntrinsic<'a> = dyn FnMut(RenderId, Intrinsic) -> f64 + 'a;

impl TableColumnWidth {
    fn intrinsic(
        &self,
        cells: &[RenderId],
        container: f64,
        which: Intrinsic,
        read: &mut CellIntrinsic<'_>,
    ) -> f64 {
        match self {
            Self::Fixed(w) => *w,
            Self::Flex(_) => 0.0,
            Self::Intrinsic(_) => cells.iter().map(|&c| read(c, which)).fold(0.0, f64::max),
            Self::Fraction(f) => {
                if container.is_finite() {
                    f * container
                } else {
                    0.0
                }
            }
            Self::Min(a, b) => a
                .intrinsic(cells, container, which, read)
                .min(b.intrinsic(cells, container, which, read)),
            Self::Max(a, b) => a
                .intrinsic(cells, container, which, read)
                .max(b.intrinsic(cells, container, which, read)),
        }
    }

    /// The flex factor, if the column flexes.
    pub fn flex(&self) -> Option<f64> {
        match self {
            Self::Flex(f) => Some(*f),
            Self::Intrinsic(f) => *f,
            Self::Fixed(_) | Self::Fraction(_) => None,
            Self::Min(a, b) => match (a.flex(), b.flex()) {
                (Some(x), Some(y)) => Some(x.min(y)),
                (x, None) => x,
                (None, y) => y,
            },
            Self::Max(a, b) => match (a.flex(), b.flex()) {
                (Some(x), Some(y)) => Some(x.max(y)),
                (x, None) => x,
                (None, y) => y,
            },
        }
    }
}

/// How a cell sits vertically in its row. Flutter's
/// `TableCellVerticalAlignment`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableCellVerticalAlignment {
    /// At the top.
    #[default]
    Top,
    /// Centered.
    Middle,
    /// At the bottom.
    Bottom,
    /// Baselines lined up across the row (needs the table's
    /// `text_baseline`). A cell without a baseline sits at the top.
    Baseline,
    /// Stretched to the row's height (the cell does not make the row
    /// taller).
    Fill,
}

/// The lines of a table. Flutter's `TableBorder` without rounded corners.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableBorder {
    /// The top edge.
    pub top: BorderSide,
    /// The right edge.
    pub right: BorderSide,
    /// The bottom edge.
    pub bottom: BorderSide,
    /// The left edge.
    pub left: BorderSide,
    /// Between rows.
    pub horizontal_inside: BorderSide,
    /// Between columns.
    pub vertical_inside: BorderSide,
}

impl TableBorder {
    /// The same side everywhere, Flutter's `TableBorder.all`.
    pub fn all(side: BorderSide) -> Self {
        Self {
            top: side,
            right: side,
            bottom: side,
            left: side,
            horizontal_inside: side,
            vertical_inside: side,
        }
    }

    /// Only the inside lines, Flutter's `TableBorder.symmetric(inside:)`.
    pub fn inside(side: BorderSide) -> Self {
        Self {
            horizontal_inside: side,
            vertical_inside: side,
            ..Self::none()
        }
    }

    fn none() -> Self {
        Self {
            top: BorderSide::NONE,
            right: BorderSide::NONE,
            bottom: BorderSide::NONE,
            left: BorderSide::NONE,
            horizontal_inside: BorderSide::NONE,
            vertical_inside: BorderSide::NONE,
        }
    }

    /// Paints the lines: the inside ones centered on the row and column
    /// boundaries, then the outer edges inside `rect`. Flutter's
    /// `TableBorder.paint`.
    fn paint(&self, canvas: &mut molt_paint::Canvas, rect: Rect, rows: &[f64], columns: &[f64]) {
        let fill = |canvas: &mut molt_paint::Canvas, r: Rect, side: BorderSide| {
            let mut paint = Paint::new();
            paint.color = side.color;
            canvas.draw_rect(r, &paint);
        };
        if self.vertical_inside.is_visible() {
            let w = self.vertical_inside.width;
            for &x in columns {
                fill(
                    canvas,
                    Rect::from_ltwh(rect.left + x - w / 2.0, rect.top, w, rect.height()),
                    self.vertical_inside,
                );
            }
        }
        if self.horizontal_inside.is_visible() {
            let w = self.horizontal_inside.width;
            for &y in rows {
                fill(
                    canvas,
                    Rect::from_ltwh(rect.left, rect.top + y - w / 2.0, rect.width(), w),
                    self.horizontal_inside,
                );
            }
        }
        let outer = Border {
            top: self.top,
            right: self.right,
            bottom: self.bottom,
            left: self.left,
        };
        BoxDecoration::new().with_border(outer).paint(canvas, rect);
    }
}

/// The parent data of a table cell: its own vertical alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableCellParentData {
    /// Overrides the table's default alignment for this cell.
    pub vertical_alignment: Option<TableCellVerticalAlignment>,
}

/// Lays out cells in rows and columns. Flutter's `RenderTable`. The
/// children are the cells, row by row; `columns` says how many per row.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderTable {
    /// Cells per row.
    pub columns: usize,
    /// Widths of particular columns.
    pub column_widths: HashMap<usize, TableColumnWidth>,
    /// The width of the other columns.
    pub default_column_width: TableColumnWidth,
    /// Which way columns run.
    pub text_direction: TextDirection,
    /// The lines.
    pub border: Option<TableBorder>,
    /// A decoration behind each row, by row.
    pub row_decorations: Vec<Option<BoxDecoration>>,
    /// The alignment of cells without their own.
    pub default_vertical_alignment: TableCellVerticalAlignment,
    /// The baseline baseline-aligned cells use.
    pub text_baseline: Option<TextBaseline>,
    column_lefts: Vec<f64>,
    row_tops: Vec<f64>,
    baseline_distance: Option<f64>,
}

impl RenderTable {
    /// An empty table of `columns` columns, every column a flex of 1.
    pub fn new(columns: usize) -> Self {
        Self {
            columns,
            column_widths: HashMap::new(),
            default_column_width: TableColumnWidth::Flex(1.0),
            text_direction: TextDirection::Ltr,
            border: None,
            row_decorations: Vec::new(),
            default_vertical_alignment: TableCellVerticalAlignment::Top,
            text_baseline: None,
            column_lefts: Vec::new(),
            row_tops: Vec::new(),
            baseline_distance: None,
        }
    }

    /// The left edge of each column after layout.
    pub fn column_lefts(&self) -> &[f64] {
        &self.column_lefts
    }

    /// The top of each row, then the table's bottom, after layout.
    pub fn row_tops(&self) -> &[f64] {
        &self.row_tops
    }

    /// The first row's baseline after layout, if it has baseline cells.
    pub fn baseline_distance(&self) -> Option<f64> {
        self.baseline_distance
    }

    fn rows(&self, children: usize) -> usize {
        children.checked_div(self.columns).unwrap_or(0)
    }

    fn column_width(&self, x: usize) -> &TableColumnWidth {
        self.column_widths.get(&x).unwrap_or(&self.default_column_width)
    }

    /// The cells of column `x`.
    fn column_cells(&self, children: &[RenderId], x: usize) -> Vec<RenderId> {
        children
            .iter()
            .skip(x)
            .step_by(self.columns.max(1))
            .copied()
            .collect()
    }

    /// Flutter's `_computeColumnWidths`.
    fn compute_column_widths(
        &self,
        children: &[RenderId],
        constraints: BoxConstraints,
        read: &mut CellIntrinsic<'_>,
    ) -> Vec<f64> {
        const TOLERANCE: f64 = 1e-10;
        let columns = self.columns;
        let max_width = constraints.max_width;
        let min_width = constraints.min_width;
        let mut widths = vec![0.0; columns];
        let mut min_widths = vec![0.0; columns];
        let mut flexes: Vec<Option<f64>> = vec![None; columns];
        let mut table_width = 0.0;
        let mut unflexed_width = 0.0;
        let mut total_flex = 0.0;
        for x in 0..columns {
            let column = self.column_width(x);
            let cells = self.column_cells(children, x);
            let max = column.intrinsic(&cells, max_width, Intrinsic::Max, read);
            widths[x] = max;
            table_width += max;
            min_widths[x] = column.intrinsic(&cells, max_width, Intrinsic::Min, read);
            match column.flex() {
                Some(flex) => {
                    flexes[x] = Some(flex);
                    total_flex += flex;
                }
                None => unflexed_width += max,
            }
        }
        if total_flex > 0.0 {
            let target = if max_width.is_finite() {
                max_width
            } else {
                min_width
            };
            if table_width < target {
                let remaining = target - unflexed_width;
                for x in 0..columns {
                    if let Some(flex) = flexes[x] {
                        let share = remaining * flex / total_flex;
                        if widths[x] < share {
                            table_width += share - widths[x];
                            widths[x] = share;
                        }
                    }
                }
            }
        } else if table_width < min_width && columns > 0 {
            let delta = (min_width - table_width) / count_f64(columns);
            for w in &mut widths {
                *w += delta;
            }
            table_width = min_width;
        }
        if table_width > max_width {
            let mut deficit = table_width - max_width;
            let mut available = columns;
            while deficit > TOLERANCE && total_flex > TOLERANCE {
                let mut new_total = 0.0;
                for x in 0..columns {
                    let Some(flex) = flexes[x] else {
                        continue;
                    };
                    let new_width = widths[x] - deficit * flex / total_flex;
                    if new_width <= min_widths[x] {
                        deficit -= widths[x] - min_widths[x];
                        widths[x] = min_widths[x];
                        flexes[x] = None;
                        available -= 1;
                    } else {
                        deficit -= widths[x] - new_width;
                        widths[x] = new_width;
                        new_total += flex;
                    }
                }
                total_flex = new_total;
            }
            while deficit > TOLERANCE && available > 0 {
                let delta = deficit / count_f64(available);
                let mut new_available = 0;
                for x in 0..columns {
                    let room = widths[x] - min_widths[x];
                    if room > 0.0 {
                        if room <= delta {
                            deficit -= room;
                            widths[x] = min_widths[x];
                        } else {
                            deficit -= delta;
                            widths[x] -= delta;
                            new_available += 1;
                        }
                    }
                }
                available = new_available;
            }
        }
        widths
    }

    fn alignment_of(&self, data: Option<&TableCellParentData>) -> TableCellVerticalAlignment {
        data.and_then(|d| d.vertical_alignment)
            .unwrap_or(self.default_vertical_alignment)
    }

    /// The left of each column for `widths`, in the text direction.
    fn lefts(&self, widths: &[f64]) -> Vec<f64> {
        let total: f64 = widths.iter().sum();
        let mut lefts = Vec::with_capacity(widths.len());
        let mut x = 0.0;
        for &w in widths {
            lefts.push(match self.text_direction {
                TextDirection::Ltr => x,
                TextDirection::Rtl => total - x - w,
            });
            x += w;
        }
        lefts
    }

    /// Lays out the cells of row `y` at `top` and returns the row's height.
    fn layout_row(
        &mut self,
        ctx: &mut LayoutCtx<'_>,
        cells: &[RenderId],
        widths: &[f64],
        top: f64,
        y: usize,
    ) -> f64 {
        use TableCellVerticalAlignment as A;
        let mut height: f64 = 0.0;
        let mut before: f64 = 0.0;
        let mut after: f64 = 0.0;
        let mut have_baseline = false;
        let mut baselines = vec![None; cells.len()];
        let mut aligns = Vec::with_capacity(cells.len());
        for (x, &cell) in cells.iter().enumerate() {
            let align = self.alignment_of(ctx.child_parent_data::<TableCellParentData>(cell));
            aligns.push(align);
            match align {
                A::Baseline => {
                    let size = ctx.layout_child(cell, BoxConstraints::tight_for(Some(widths[x]), None));
                    let baseline = self.text_baseline.and_then(|b| ctx.child_baseline(cell, b));
                    if let Some(b) = baseline {
                        before = before.max(b);
                        after = after.max(size.height - b);
                        baselines[x] = Some(b);
                        have_baseline = true;
                    } else {
                        height = height.max(size.height);
                    }
                }
                A::Top | A::Middle | A::Bottom => {
                    let size = ctx.layout_child(cell, BoxConstraints::tight_for(Some(widths[x]), None));
                    height = height.max(size.height);
                }
                A::Fill => {}
            }
        }
        if have_baseline {
            if y == 0 {
                self.baseline_distance = Some(before);
            }
            height = height.max(before + after);
        }
        for (x, &cell) in cells.iter().enumerate() {
            let left = self.column_lefts[x];
            let dy = match aligns[x] {
                A::Baseline => baselines[x].map_or(0.0, |b| before - b),
                A::Top => 0.0,
                A::Middle => (height - ctx.child_size(cell).height) / 2.0,
                A::Bottom => height - ctx.child_size(cell).height,
                A::Fill => {
                    ctx.layout_child(cell, BoxConstraints::tight_for(Some(widths[x]), Some(height)));
                    0.0
                }
            };
            ctx.position_child(cell, Offset::new(left, top + dy));
        }
        height
    }
}

/// `n` as a float (column counts are small).
#[allow(clippy::cast_precision_loss)]
fn count_f64(n: usize) -> f64 {
    n as f64
}

fn layout_reader<'a>(ctx: &'a mut LayoutCtx<'_>) -> impl FnMut(RenderId, Intrinsic) -> f64 + 'a {
    move |cell, which| match which {
        Intrinsic::Min => ctx.child_min_intrinsic_width(cell, f64::INFINITY),
        Intrinsic::Max => ctx.child_max_intrinsic_width(cell, f64::INFINITY),
    }
}

fn intrinsic_reader<'a>(ctx: &'a mut IntrinsicCtx<'_>) -> impl FnMut(RenderId, Intrinsic) -> f64 + 'a {
    move |cell, which| match which {
        Intrinsic::Min => ctx.child_min_intrinsic_width(cell, f64::INFINITY),
        Intrinsic::Max => ctx.child_max_intrinsic_width(cell, f64::INFINITY),
    }
}

impl RenderObject for RenderTable {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        let children = ctx.children();
        let rows = self.rows(children.len());
        self.baseline_distance = None;
        if rows == 0 || self.columns == 0 {
            self.column_lefts.clear();
            self.row_tops = vec![0.0];
            return constraints.constrain(Size::ZERO);
        }
        let widths = self.compute_column_widths(&children, constraints, &mut layout_reader(ctx));
        let table_width: f64 = widths.iter().sum();
        self.column_lefts = self.lefts(&widths);
        let mut row_tops = Vec::with_capacity(rows + 1);
        let mut top = 0.0;
        for y in 0..rows {
            row_tops.push(top);
            let cells = &children[y * self.columns..(y + 1) * self.columns];
            top += self.layout_row(ctx, cells, &widths, top, y);
        }
        row_tops.push(top);
        self.row_tops = row_tops;
        constraints.constrain(Size::new(table_width, top))
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let size = ctx.size();
        for (y, decoration) in self.row_decorations.iter().enumerate() {
            let (Some(decoration), Some(&top), Some(&bottom)) =
                (decoration, self.row_tops.get(y), self.row_tops.get(y + 1))
            else {
                continue;
            };
            let rect = Rect::from_ltwh(offset.dx, offset.dy + top, size.width, bottom - top);
            decoration.paint(ctx.canvas(), rect);
        }
        ctx.paint_children(offset);
        if let Some(border) = &self.border
            && self.row_tops.len() > 1
        {
            let rect = Rect::from_origin_size(offset, size);
            let rows = &self.row_tops[1..self.row_tops.len() - 1];
            let mut columns: Vec<f64> = match self.text_direction {
                TextDirection::Ltr => self.column_lefts.iter().skip(1).copied().collect(),
                TextDirection::Rtl => self
                    .column_lefts
                    .iter()
                    .take(self.column_lefts.len().saturating_sub(1))
                    .copied()
                    .collect(),
            };
            columns.sort_by(f64::total_cmp);
            border.paint(ctx.canvas(), rect, rows, &columns);
        }
    }

    fn compute_min_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        let children: Vec<RenderId> = ctx.children().collect();
        let mut read = intrinsic_reader(ctx);
        (0..self.columns)
            .map(|x| {
                self.column_width(x).intrinsic(
                    &self.column_cells(&children, x),
                    f64::INFINITY,
                    Intrinsic::Min,
                    &mut read,
                )
            })
            .sum()
    }

    fn compute_max_intrinsic_width(&self, ctx: &mut IntrinsicCtx<'_>, _height: f64) -> f64 {
        let children: Vec<RenderId> = ctx.children().collect();
        let mut read = intrinsic_reader(ctx);
        (0..self.columns)
            .map(|x| {
                self.column_width(x).intrinsic(
                    &self.column_cells(&children, x),
                    f64::INFINITY,
                    Intrinsic::Max,
                    &mut read,
                )
            })
            .sum()
    }

    fn compute_min_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.compute_max_intrinsic_height(ctx, width)
    }

    fn compute_max_intrinsic_height(&self, ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        let children: Vec<RenderId> = ctx.children().collect();
        let rows = self.rows(children.len());
        if rows == 0 {
            return 0.0;
        }
        let widths = self.compute_column_widths(
            &children,
            BoxConstraints::tight_for(Some(width), None),
            &mut intrinsic_reader(ctx),
        );
        (0..rows)
            .map(|y| {
                (0..self.columns)
                    .map(|x| ctx.child_max_intrinsic_height(children[y * self.columns + x], widths[x]))
                    .fold(0.0, f64::max)
            })
            .sum()
    }

    fn compute_dry_layout(&self, ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        let children: Vec<RenderId> = ctx.children().collect();
        let rows = self.rows(children.len());
        if rows == 0 {
            return constraints.constrain(Size::ZERO);
        }
        let widths = self.compute_column_widths(&children, constraints, &mut intrinsic_reader(ctx));
        let height: f64 = (0..rows)
            .map(|y| {
                (0..self.columns)
                    .map(|x| {
                        ctx.child_dry_layout(
                            children[y * self.columns + x],
                            BoxConstraints::tight_for(Some(widths[x]), None),
                        )
                        .height
                    })
                    .fold(0.0, f64::max)
            })
            .sum();
        constraints.constrain(Size::new(widths.iter().sum(), height))
    }

    fn compute_distance_to_actual_baseline(
        &self,
        _ctx: &BaselineCtx<'_>,
        _baseline: TextBaseline,
    ) -> Option<f64> {
        self.baseline_distance
    }

    fn debug_name(&self) -> &'static str {
        "RenderTable"
    }
}

/// A row of a [`Table`]. Flutter's `TableRow`.
#[derive(Clone, Debug, Default)]
pub struct TableRow {
    /// The cells.
    pub children: Vec<Widget>,
    /// Painted behind the row.
    pub decoration: Option<BoxDecoration>,
}

impl TableRow {
    /// A row of `children`.
    pub fn new(children: impl IntoIterator<Item = Widget>) -> Self {
        Self {
            children: children.into_iter().collect(),
            decoration: None,
        }
    }

    /// Paints `decoration` behind the row.
    pub fn decoration(mut self, decoration: BoxDecoration) -> Self {
        self.decoration = Some(decoration);
        self
    }
}

/// Cells in rows and columns. Flutter's `Table`. Rows shorter than the
/// longest are padded with empty cells (Flutter asserts equal lengths).
#[derive(Clone)]
pub struct Table {
    cells: Vec<Widget>,
    columns: usize,
    row_decorations: Vec<Option<BoxDecoration>>,
    column_widths: HashMap<usize, TableColumnWidth>,
    default_column_width: TableColumnWidth,
    text_direction: Option<TextDirection>,
    border: Option<TableBorder>,
    default_vertical_alignment: TableCellVerticalAlignment,
    text_baseline: Option<TextBaseline>,
}

impl fmt::Debug for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Table")
            .field("columns", &self.columns)
            .field("rows", &self.row_decorations.len())
            .finish_non_exhaustive()
    }
}

impl Table {
    /// A table of `rows`.
    pub fn new(rows: impl IntoIterator<Item = TableRow>) -> Self {
        let rows: Vec<TableRow> = rows.into_iter().collect();
        let columns = rows.iter().map(|r| r.children.len()).max().unwrap_or(0);
        let mut cells = Vec::with_capacity(rows.len() * columns);
        let mut row_decorations = Vec::with_capacity(rows.len());
        for row in rows {
            let missing = columns - row.children.len();
            cells.extend(row.children);
            cells.extend((0..missing).map(|_| crate::SizedBox::shrink().into_widget()));
            row_decorations.push(row.decoration);
        }
        Self {
            cells,
            columns,
            row_decorations,
            column_widths: HashMap::new(),
            default_column_width: TableColumnWidth::Flex(1.0),
            text_direction: None,
            border: None,
            default_vertical_alignment: TableCellVerticalAlignment::Top,
            text_baseline: None,
        }
    }

    /// The width of column `index`.
    pub fn column_width(mut self, index: usize, width: TableColumnWidth) -> Self {
        self.column_widths.insert(index, width);
        self
    }

    /// The width of columns without their own. Default a flex of 1.
    pub fn default_column_width(mut self, width: TableColumnWidth) -> Self {
        self.default_column_width = width;
        self
    }

    /// Which way columns run. Default the ambient [`Directionality`].
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.text_direction = Some(direction);
        self
    }

    /// The lines.
    pub fn border(mut self, border: TableBorder) -> Self {
        self.border = Some(border);
        self
    }

    /// The alignment of cells without their own.
    pub fn default_vertical_alignment(mut self, alignment: TableCellVerticalAlignment) -> Self {
        self.default_vertical_alignment = alignment;
        self
    }

    /// The baseline for baseline-aligned cells.
    pub fn text_baseline(mut self, baseline: TextBaseline) -> Self {
        self.text_baseline = Some(baseline);
        self
    }

    fn configure(&self, cx: &mut BuildCx<'_>, render: &mut RenderTable) {
        render.columns = self.columns;
        render.column_widths.clone_from(&self.column_widths);
        render.default_column_width = self.default_column_width.clone();
        render.text_direction = self.text_direction.unwrap_or_else(|| Directionality::of(cx));
        render.border = self.border;
        render.row_decorations.clone_from(&self.row_decorations);
        render.default_vertical_alignment = self.default_vertical_alignment;
        render.text_baseline = self.text_baseline;
    }
}

impl RenderObjectWidget for Table {
    type Render = RenderTable;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderTable {
        let mut render = RenderTable::new(self.columns);
        self.configure(cx, &mut render);
        render
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderTable>) {
        let mut new = render
            .get()
            .cloned()
            .unwrap_or_else(|| RenderTable::new(self.columns));
        self.configure(cx, &mut new);
        let layout_changed = |r: &RenderTable| {
            r.columns != new.columns
                || r.column_widths != new.column_widths
                || r.default_column_width != new.default_column_width
                || r.text_direction != new.text_direction
                || r.default_vertical_alignment != new.default_vertical_alignment
                || r.text_baseline != new.text_baseline
        };
        if !render.layout_if(layout_changed, |r| *r = new.clone()) {
            render.paint_if(|r| *r != new, |r| *r = new.clone());
        }
    }

    fn children(&self) -> Children<'_> {
        Children::Many(&self.cells)
    }
}

/// Gives a table cell its own vertical alignment. Flutter's `TableCell`.
#[derive(Clone, Debug)]
pub struct TableCell {
    vertical_alignment: Option<TableCellVerticalAlignment>,
    child: Widget,
}

impl TableCell {
    /// A cell around `child` with the table's default alignment.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            vertical_alignment: None,
            child: child.into_widget(),
        }
    }

    /// Sets the cell's alignment.
    pub fn vertical_alignment(mut self, alignment: TableCellVerticalAlignment) -> Self {
        self.vertical_alignment = Some(alignment);
        self
    }
}

impl ParentDataWidget for TableCell {
    type Data = TableCellParentData;

    fn child(&self) -> &Widget {
        &self.child
    }

    fn parent_data(&self) -> TableCellParentData {
        TableCellParentData {
            vertical_alignment: self.vertical_alignment,
        }
    }
}
