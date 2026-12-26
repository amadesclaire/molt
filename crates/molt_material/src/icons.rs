//! Vector icons. molt has no icon font, so an [`IconData`] holds paths in a
//! 24 x 24 box, and [`Icon`] scales and paints them. The built-in set in
//! [`Icons`] is a small collection of simple geometric originals; it does
//! not reproduce the Material Icons glyphs.

use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;

use molt_core::{Affine, Color, Offset, RRect, Radius, Rect, Size, TextDirection};
use molt_paint::{Canvas, Paint, Path, StrokeCap, StrokeJoin};
use molt_widgets::{
    BuildCx, CustomPaint, CustomPainter, Directionality, IntoWidget, SizedBox, StatelessWidget, Widget,
};

use crate::icon_theme::IconTheme;

/// The side of the box icon paths are drawn in.
pub const ICON_BOX: f64 = 24.0;

/// A vector icon in a 24 x 24 box: a filled part and a stroked part, either
/// of which may be empty. Flutter's `IconData`, with paths instead of a
/// font code point.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IconData {
    /// Filled with the icon color.
    pub fill: Path,
    /// Stroked with the icon color, round caps and joins.
    pub stroke: Path,
    /// Width of the stroke in the 24 x 24 box.
    pub stroke_width: f64,
    /// Whether the icon is mirrored in right-to-left text, like arrows.
    pub match_text_direction: bool,
}

impl IconData {
    /// An icon with only a filled part.
    pub fn filled(path: Path) -> Self {
        Self {
            fill: path,
            stroke: Path::new(),
            stroke_width: 0.0,
            match_text_direction: false,
        }
    }

    /// An icon with only a stroked part.
    pub fn stroked(path: Path, width: f64) -> Self {
        Self {
            fill: Path::new(),
            stroke: path,
            stroke_width: width,
            match_text_direction: false,
        }
    }

    /// An icon with both parts.
    pub fn new(fill: Path, stroke: Path, stroke_width: f64) -> Self {
        Self {
            fill,
            stroke,
            stroke_width,
            match_text_direction: false,
        }
    }

    /// Marks the icon as mirrored in right-to-left text.
    #[must_use]
    pub fn mirrored_in_rtl(mut self) -> Self {
        self.match_text_direction = true;
        self
    }

    /// Paints the icon into `rect` with `color`, mirrored when `mirror`.
    pub fn paint(&self, canvas: &mut Canvas, rect: Rect, color: Color, mirror: bool) {
        let scale = rect.width().min(rect.height()) / ICON_BOX;
        let mut transform = Affine::scale(scale, scale);
        if mirror {
            transform = Affine::new([-1.0, 0.0, 0.0, 1.0, ICON_BOX, 0.0]).then(transform);
        }
        let transform = transform.then(Affine::translate(rect.top_left()));
        if !self.fill.is_empty() {
            canvas.draw_path(&self.fill.transform(&transform), &Paint::fill(color));
        }
        if !self.stroke.is_empty() {
            let paint = Paint::stroke(color, self.stroke_width * scale)
                .with_stroke_cap(StrokeCap::Round)
                .with_stroke_join(StrokeJoin::Round);
            canvas.draw_path(&self.stroke.transform(&transform), &paint);
        }
    }
}

fn p(x: f64, y: f64) -> Offset {
    Offset::new(x, y)
}

/// A path through `points`, open.
fn polyline(points: &[(f64, f64)]) -> Path {
    let mut path = Path::new();
    add_polyline(&mut path, points);
    path
}

fn add_polyline(path: &mut Path, points: &[(f64, f64)]) {
    if let Some(&(x, y)) = points.first() {
        path.move_to(p(x, y));
        for &(x, y) in &points[1..] {
            path.line_to(p(x, y));
        }
    }
}

fn circle(path: &mut Path, cx: f64, cy: f64, r: f64) {
    path.add_oval(Rect::from_center(p(cx, cy), 2.0 * r, 2.0 * r));
}

/// The built-in icons, simple originals drawn for molt.
#[derive(Debug)]
pub struct Icons;

impl Icons {
    /// A plus sign.
    pub fn add() -> IconData {
        let mut path = polyline(&[(12.0, 5.0), (12.0, 19.0)]);
        add_polyline(&mut path, &[(5.0, 12.0), (19.0, 12.0)]);
        IconData::stroked(path, 2.0)
    }

    /// An X.
    pub fn close() -> IconData {
        let mut path = polyline(&[(6.0, 6.0), (18.0, 18.0)]);
        add_polyline(&mut path, &[(18.0, 6.0), (6.0, 18.0)]);
        IconData::stroked(path, 2.0)
    }

    /// A check mark.
    pub fn check() -> IconData {
        IconData::stroked(polyline(&[(5.0, 12.5), (9.5, 17.0), (19.0, 7.5)]), 2.0)
    }

    /// Three horizontal bars.
    pub fn menu() -> IconData {
        let mut path = Path::new();
        for y in [7.0, 12.0, 17.0] {
            add_polyline(&mut path, &[(4.0, y), (20.0, y)]);
        }
        IconData::stroked(path, 2.0)
    }

    /// An arrow pointing to the start.
    pub fn arrow_back() -> IconData {
        let mut path = polyline(&[(19.0, 12.0), (5.0, 12.0)]);
        add_polyline(&mut path, &[(11.0, 6.0), (5.0, 12.0), (11.0, 18.0)]);
        IconData::stroked(path, 2.0).mirrored_in_rtl()
    }

    /// An arrow pointing to the end.
    pub fn arrow_forward() -> IconData {
        let mut path = polyline(&[(5.0, 12.0), (19.0, 12.0)]);
        add_polyline(&mut path, &[(13.0, 6.0), (19.0, 12.0), (13.0, 18.0)]);
        IconData::stroked(path, 2.0).mirrored_in_rtl()
    }

    /// A chevron pointing left.
    pub fn chevron_left() -> IconData {
        IconData::stroked(polyline(&[(15.0, 6.0), (9.0, 12.0), (15.0, 18.0)]), 2.0)
    }

    /// A chevron pointing right.
    pub fn chevron_right() -> IconData {
        IconData::stroked(polyline(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)]), 2.0)
    }

    /// A chevron pointing up.
    pub fn chevron_up() -> IconData {
        IconData::stroked(polyline(&[(6.0, 15.0), (12.0, 9.0), (18.0, 15.0)]), 2.0)
    }

    /// A chevron pointing down.
    pub fn chevron_down() -> IconData {
        IconData::stroked(polyline(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]), 2.0)
    }

    /// A magnifying glass.
    pub fn search() -> IconData {
        let mut path = Path::new();
        circle(&mut path, 10.0, 10.0, 6.0);
        add_polyline(&mut path, &[(14.5, 14.5), (20.0, 20.0)]);
        IconData::stroked(path, 2.0)
    }

    /// Three dots in a column.
    pub fn more_vert() -> IconData {
        let mut path = Path::new();
        for y in [5.0, 12.0, 19.0] {
            circle(&mut path, 12.0, y, 2.0);
        }
        IconData::filled(path)
    }

    /// A five-pointed star.
    pub fn star() -> IconData {
        let mut path = Path::new();
        let (cx, cy, outer, inner) = (12.0, 12.6, 10.0, 4.1);
        for i in 0..10 {
            let r = if i % 2 == 0 { outer } else { inner };
            let angle = -FRAC_PI_2 + f64::from(i) * PI / 5.0;
            let point = p(cx + r * angle.cos(), cy + r * angle.sin());
            if i == 0 {
                path.move_to(point);
            } else {
                path.line_to(point);
            }
        }
        path.close();
        IconData::filled(path)
    }

    /// A heart.
    pub fn favorite() -> IconData {
        let mut path = Path::new();
        path.move_to(p(12.0, 20.5));
        path.cubic_to(p(7.0, 17.0), p(3.0, 13.5), p(3.0, 8.8));
        path.cubic_to(p(3.0, 6.0), p(5.2, 4.0), p(7.8, 4.0));
        path.cubic_to(p(9.6, 4.0), p(11.1, 5.0), p(12.0, 6.4));
        path.cubic_to(p(12.9, 5.0), p(14.4, 4.0), p(16.2, 4.0));
        path.cubic_to(p(18.8, 4.0), p(21.0, 6.0), p(21.0, 8.8));
        path.cubic_to(p(21.0, 13.5), p(17.0, 17.0), p(12.0, 20.5));
        path.close();
        IconData::filled(path)
    }

    /// A house outline.
    pub fn home() -> IconData {
        let mut path = polyline(&[(3.5, 11.5), (12.0, 4.0), (20.5, 11.5)]);
        add_polyline(&mut path, &[(6.0, 9.5), (6.0, 20.0), (18.0, 20.0), (18.0, 9.5)]);
        add_polyline(
            &mut path,
            &[(10.0, 20.0), (10.0, 14.0), (14.0, 14.0), (14.0, 20.0)],
        );
        IconData::stroked(path, 2.0)
    }

    /// A simplified gear: eight square teeth around a ring.
    pub fn settings() -> IconData {
        let mut path = Path::new();
        let (outer, inner) = (9.5, 7.0);
        let teeth = 8;
        let step = TAU / f64::from(teeth);
        let half_tooth = step * 0.22;
        for i in 0..teeth {
            let a = f64::from(i) * step;
            let pts = [
                (inner, a - step / 2.0 + half_tooth),
                (inner, a - half_tooth * 1.4),
                (outer, a - half_tooth),
                (outer, a + half_tooth),
                (inner, a + half_tooth * 1.4),
            ];
            for (j, (r, angle)) in pts.into_iter().enumerate() {
                let point = p(12.0 + r * angle.cos(), 12.0 + r * angle.sin());
                if i == 0 && j == 0 {
                    path.move_to(point);
                } else {
                    path.line_to(point);
                }
            }
        }
        path.close();
        circle(&mut path, 12.0, 12.0, 3.0);
        IconData::stroked(path, 1.8)
    }

    /// A person: head and shoulders.
    pub fn person() -> IconData {
        let mut path = Path::new();
        circle(&mut path, 12.0, 8.0, 4.0);
        path.move_to(p(4.0, 20.0));
        path.cubic_to(p(4.0, 15.6), p(7.6, 13.0), p(12.0, 13.0));
        path.cubic_to(p(16.4, 13.0), p(20.0, 15.6), p(20.0, 20.0));
        path.close();
        IconData::filled(path)
    }

    /// A trash can.
    pub fn delete() -> IconData {
        let mut path = polyline(&[(4.0, 6.0), (20.0, 6.0)]);
        add_polyline(&mut path, &[(9.0, 6.0), (9.0, 3.5), (15.0, 3.5), (15.0, 6.0)]);
        add_polyline(&mut path, &[(6.0, 6.0), (7.0, 20.0), (17.0, 20.0), (18.0, 6.0)]);
        add_polyline(&mut path, &[(10.0, 10.0), (10.0, 16.0)]);
        add_polyline(&mut path, &[(14.0, 10.0), (14.0, 16.0)]);
        IconData::stroked(path, 2.0)
    }

    /// A pencil.
    pub fn edit() -> IconData {
        let mut path = polyline(&[(4.0, 20.0), (4.0, 16.0), (15.0, 5.0), (19.0, 9.0), (8.0, 20.0)]);
        path.close();
        add_polyline(&mut path, &[(12.5, 7.5), (16.5, 11.5)]);
        IconData::stroked(path, 2.0)
    }

    /// An "i" in a circle.
    pub fn info() -> IconData {
        let mut stroke = Path::new();
        circle(&mut stroke, 12.0, 12.0, 9.0);
        add_polyline(&mut stroke, &[(12.0, 11.0), (12.0, 16.5)]);
        let mut fill = Path::new();
        circle(&mut fill, 12.0, 7.75, 1.25);
        IconData::new(fill, stroke, 2.0)
    }

    /// An exclamation mark in a triangle.
    pub fn warning() -> IconData {
        let mut stroke = polyline(&[(12.0, 3.5), (21.5, 20.0), (2.5, 20.0)]);
        stroke.close();
        add_polyline(&mut stroke, &[(12.0, 9.5), (12.0, 14.0)]);
        let mut fill = Path::new();
        circle(&mut fill, 12.0, 17.0, 1.2);
        IconData::new(fill, stroke, 2.0)
    }

    /// An exclamation mark in a circle.
    pub fn error() -> IconData {
        let mut stroke = Path::new();
        circle(&mut stroke, 12.0, 12.0, 9.0);
        add_polyline(&mut stroke, &[(12.0, 7.0), (12.0, 13.0)]);
        let mut fill = Path::new();
        circle(&mut fill, 12.0, 16.5, 1.25);
        IconData::new(fill, stroke, 2.0)
    }

    /// An empty rounded square, the unchecked checkbox mark.
    pub fn check_box_outline_blank() -> IconData {
        let mut path = Path::new();
        path.add_rrect(RRect::from_rect_and_radius(
            Rect::from_ltrb(4.0, 4.0, 20.0, 20.0),
            Radius::circular(2.0),
        ));
        IconData::stroked(path, 2.0)
    }

    /// A rounded square with a check mark, the checked checkbox mark.
    pub fn check_box() -> IconData {
        let mut path = Path::new();
        path.add_rrect(RRect::from_rect_and_radius(
            Rect::from_ltrb(4.0, 4.0, 20.0, 20.0),
            Radius::circular(2.0),
        ));
        add_polyline(&mut path, &[(7.5, 12.0), (10.5, 15.0), (16.5, 9.0)]);
        IconData::stroked(path, 2.0)
    }

    /// An empty ring, the unselected radio mark.
    pub fn radio_button_unchecked() -> IconData {
        let mut path = Path::new();
        circle(&mut path, 12.0, 12.0, 9.0);
        IconData::stroked(path, 2.0)
    }

    /// A ring with a dot, the selected radio mark.
    pub fn radio_button_checked() -> IconData {
        let mut stroke = Path::new();
        circle(&mut stroke, 12.0, 12.0, 9.0);
        let mut fill = Path::new();
        circle(&mut fill, 12.0, 12.0, 5.0);
        IconData::new(fill, stroke, 2.0)
    }

    /// A calendar page. For opening a date picker or going back to its
    /// calendar.
    pub fn calendar_today() -> IconData {
        let mut path = Path::new();
        path.add_rect(Rect::from_ltrb(4.0, 5.0, 20.0, 21.0));
        add_polyline(&mut path, &[(8.0, 3.0), (8.0, 5.0)]);
        add_polyline(&mut path, &[(16.0, 3.0), (16.0, 5.0)]);
        add_polyline(&mut path, &[(4.0, 9.5), (20.0, 9.5)]);
        IconData::stroked(path, 2.0)
    }

    /// A clock face. For opening a time picker or going back to its dial.
    pub fn schedule() -> IconData {
        let mut path = Path::new();
        circle(&mut path, 12.0, 12.0, 9.0);
        add_polyline(&mut path, &[(12.0, 7.0), (12.0, 12.0), (15.5, 14.5)]);
        IconData::stroked(path, 2.0)
    }

    /// A keyboard.
    pub fn keyboard() -> IconData {
        let mut stroke = Path::new();
        stroke.add_rrect(RRect::from_rect_and_radius(
            Rect::from_ltrb(3.0, 6.0, 21.0, 18.0),
            Radius::circular(1.0),
        ));
        let mut fill = Path::new();
        for y in [9.0, 12.0] {
            for x in [6.5, 9.5, 12.5, 15.5] {
                fill.add_rect(Rect::from_ltwh(x, y - 0.5, 2.0, 2.0));
            }
        }
        fill.add_rect(Rect::from_ltwh(8.5, 14.25, 7.0, 1.75));
        IconData::new(fill, stroke, 2.0)
    }

    /// An arrow pointing up.
    pub fn arrow_upward() -> IconData {
        let mut path = polyline(&[(12.0, 19.0), (12.0, 5.0)]);
        add_polyline(&mut path, &[(6.0, 11.0), (12.0, 5.0), (18.0, 11.0)]);
        IconData::stroked(path, 2.0)
    }
}

/// Paints an [`IconData`] at a size with a color.
#[derive(Clone, Debug, PartialEq)]
pub struct IconPainter {
    /// The icon.
    pub icon: Rc<IconData>,
    /// Its color.
    pub color: Color,
    /// Whether to mirror it.
    pub mirror: bool,
}

impl CustomPainter for IconPainter {
    fn paint(&self, canvas: &mut Canvas, size: Size) {
        let extent = size.shortest_side();
        let rect = Rect::from_center(size.center(), extent, extent);
        self.icon.paint(canvas, rect, self.color, self.mirror);
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }

    fn hit_test(&self, _position: Offset) -> Option<bool> {
        Some(false)
    }
}

/// A square vector icon, sized and colored by the [`IconTheme`] unless set.
/// Flutter's `Icon`.
#[derive(Clone, Debug)]
pub struct Icon {
    /// The icon.
    pub icon: Rc<IconData>,
    /// Side length; the icon theme's size (24 by default) when unset.
    pub size: Option<f64>,
    /// Color; the icon theme's color when unset.
    pub color: Option<Color>,
}

impl Icon {
    /// An icon showing `icon`.
    pub fn new(icon: IconData) -> Self {
        Self {
            icon: Rc::new(icon),
            size: None,
            color: None,
        }
    }

    /// Sets the size.
    pub fn size(mut self, size: f64) -> Self {
        self.size = Some(size);
        self
    }

    /// Sets the color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

impl StatelessWidget for Icon {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = IconTheme::of(cx);
        let size = self.size.or(theme.size).unwrap_or(ICON_BOX);
        let color = match self.color {
            Some(color) => color,
            None => theme.effective_color(),
        };
        let mirror =
            self.icon.match_text_direction && Directionality::maybe_of(cx) == Some(TextDirection::Rtl);
        SizedBox::new(size, size)
            .child(CustomPaint::new(IconPainter {
                icon: Rc::clone(&self.icon),
                color,
                mirror,
            }))
            .into_widget()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_stays_in_its_box() {
        let all = [
            Icons::add(),
            Icons::close(),
            Icons::check(),
            Icons::menu(),
            Icons::arrow_back(),
            Icons::arrow_forward(),
            Icons::chevron_left(),
            Icons::chevron_right(),
            Icons::chevron_up(),
            Icons::chevron_down(),
            Icons::search(),
            Icons::more_vert(),
            Icons::star(),
            Icons::favorite(),
            Icons::home(),
            Icons::settings(),
            Icons::person(),
            Icons::delete(),
            Icons::edit(),
            Icons::info(),
            Icons::warning(),
            Icons::error(),
            Icons::check_box_outline_blank(),
            Icons::check_box(),
            Icons::radio_button_unchecked(),
            Icons::radio_button_checked(),
            Icons::calendar_today(),
            Icons::schedule(),
            Icons::keyboard(),
            Icons::arrow_upward(),
        ];
        let bounds = Rect::from_ltrb(1.0, 1.0, 23.0, 23.0);
        for icon in all {
            assert!(!icon.fill.is_empty() || !icon.stroke.is_empty());
            for path in [&icon.fill, &icon.stroke] {
                if !path.is_empty() {
                    let b = path.bounds();
                    assert!(
                        b.left >= bounds.left
                            && b.top >= bounds.top
                            && b.right <= bounds.right
                            && b.bottom <= bounds.bottom,
                        "{b:?}"
                    );
                }
            }
        }
    }
}
