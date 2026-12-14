//! Golden images of real render trees: layout, paint, encode with
//! `molt_vello` and render on the GPU. Run with `UPDATE_GOLDENS=1` to
//! regenerate them.

use std::f64::consts::FRAC_PI_4;
use std::fmt::Debug;

use molt_core::{
    Affine, Alignment, BorderRadius, BoxConstraints, BoxFit, Clip, Color, EdgeInsets, Offset, Rect, Size,
    TextDirection,
};
use molt_core::{AxisDirection, ScrollDirection};
use molt_harness::{assert_golden, render_scene_to_rgba};
use molt_paint::{
    BlendMode, Border, BorderSide, BoxDecoration, BoxShadow, BoxShape, FilterQuality, Image, ImageRepeat,
    Path,
};
use molt_render::RenderImage;
use molt_render::{
    PersistentHeaderMode, RenderClipOval, RenderClipPath, RenderClipRRect, RenderClipRect, RenderColoredBox,
    RenderConstrainedBox, RenderConstrainedOverflowBox, RenderDecoratedBox, RenderFittedBox, RenderId,
    RenderObject, RenderOpacity, RenderPadding, RenderPositionedBox, RenderSliverFixedExtentList,
    RenderSliverGrid, RenderSliverList, RenderSliverPadding, RenderSliverPersistentHeader, RenderStack,
    RenderTransform, RenderTree, RenderViewport, SliverGridDelegate, SliverMultiBoxParentData,
    StackParentData,
};

/// Width and height of every image.
const SIZE: u32 = 200;

const PALE: Color = Color::from_rgba8(230, 230, 240, 255);
const TEAL: Color = Color::from_rgba8(0, 128, 128, 255);
const ORANGE: Color = Color::from_rgba8(255, 140, 0, 255);
const YELLOW: Color = Color::from_rgba8(255, 230, 120, 255);
const GREEN: Color = Color::from_rgba8(0, 160, 0, 255);

/// Unwraps a result, panicking with the error. Clippy only allows
/// `unwrap` inside `#[test]` functions, and these are helpers.
fn ok<T, E: Debug>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("{error:?}"),
    }
}

/// A small builder over a render tree.
struct Builder {
    tree: RenderTree,
}

impl Builder {
    fn new() -> Self {
        Self {
            tree: RenderTree::new(),
        }
    }

    /// Inserts `object` with `children`, in order.
    fn node(&mut self, object: impl RenderObject, children: &[RenderId]) -> RenderId {
        let id = self.tree.insert(object);
        for &child in children {
            ok(self.tree.append_child(id, child));
        }
        id
    }

    /// A box of exactly `width` x `height` around `child`.
    fn sized(&mut self, width: f64, height: f64, child: RenderId) -> RenderId {
        self.node(
            RenderConstrainedBox::new(BoxConstraints::tight(Size::new(width, height))),
            &[child],
        )
    }

    /// A solid `width` x `height` box of `color`.
    fn swatch(&mut self, width: f64, height: f64, color: Color) -> RenderId {
        let fill = self.node(RenderColoredBox::new(color), &[]);
        self.sized(width, height, fill)
    }

    /// `child` centered on a pale background filling the image.
    fn scene(&mut self, child: RenderId) -> RenderId {
        let center = self.node(RenderPositionedBox::center(), &[child]);
        self.node(RenderColoredBox::new(PALE), &[center])
    }

    /// Lays out `root` at the image size, paints it and renders it.
    fn render(mut self, root: RenderId) -> Vec<u8> {
        let size = f64::from(SIZE);
        ok(self
            .tree
            .layout(root, BoxConstraints::tight(Size::new(size, size))));
        let list = ok(self.tree.paint(root));
        let mut scene = vello::Scene::new();
        molt_vello::encode(&list, &mut scene, Affine::IDENTITY);
        render_scene_to_rgba(&scene, SIZE, SIZE)
    }
}

/// A `width` x `height` decorated box centered on the pale background.
fn decorated_scene(width: f64, height: f64, object: RenderDecoratedBox) -> Vec<u8> {
    let mut b = Builder::new();
    let deco = b.node(object, &[]);
    let sized = b.sized(width, height, deco);
    let root = b.scene(sized);
    b.render(root)
}

#[test]
fn decorated_box_color_radius_border() {
    let deco = BoxDecoration::new()
        .with_color(TEAL)
        .with_border_radius(BorderRadius::circular(24.0))
        .with_border(Border::all(BorderSide::new(Color::BLACK, 6.0)));
    let rgba = decorated_scene(140.0, 100.0, RenderDecoratedBox::background(deco));
    assert_golden!("objects/decorated_box_color_radius_border", rgba, SIZE, SIZE);
}

#[test]
fn decorated_box_non_uniform_border() {
    let border = Border::all(BorderSide::new(Color::RED, 4.0))
        .with_right(BorderSide::new(GREEN, 12.0))
        .with_bottom(BorderSide::new(Color::BLUE, 20.0))
        .with_left(BorderSide::new(ORANGE, 2.0));
    let deco = BoxDecoration::new().with_color(YELLOW).with_border(border);
    let rgba = decorated_scene(140.0, 100.0, RenderDecoratedBox::background(deco));
    assert_golden!("objects/decorated_box_non_uniform_border", rgba, SIZE, SIZE);
}

#[test]
fn decorated_box_circle() {
    // A 160 x 110 box holds a circle of diameter 110.
    let deco = BoxDecoration::new()
        .with_color(ORANGE)
        .with_shape(BoxShape::Circle)
        .with_border(Border::all(BorderSide::new(Color::BLACK, 5.0)));
    let rgba = decorated_scene(160.0, 110.0, RenderDecoratedBox::background(deco));
    assert_golden!("objects/decorated_box_circle", rgba, SIZE, SIZE);
}

#[test]
fn decorated_box_shadow() {
    // A hard shadow down-right and a blurred (approximated) one up-left.
    let deco = BoxDecoration::new()
        .with_color(Color::WHITE)
        .with_border_radius(BorderRadius::circular(12.0))
        .with_shadow(BoxShadow::new(
            Color::from_rgba8(0, 0, 0, 160),
            Offset::new(10.0, 10.0),
            0.0,
            0.0,
        ))
        .with_shadow(BoxShadow::new(
            Color::from_rgba8(0, 0, 255, 200),
            Offset::new(-8.0, -8.0),
            12.0,
            2.0,
        ));
    let rgba = decorated_scene(110.0, 90.0, RenderDecoratedBox::background(deco));
    assert_golden!("objects/decorated_box_shadow", rgba, SIZE, SIZE);
}

#[test]
fn decorated_box_foreground() {
    // A thick border in front of a child that fills the box. As a background
    // the child would hide it.
    let mut b = Builder::new();
    let child = b.node(RenderColoredBox::new(TEAL), &[]);
    let deco = b.node(
        RenderDecoratedBox::foreground(BoxDecoration::new().with_border(Border::all(BorderSide::new(
            Color::from_rgba8(255, 0, 0, 180),
            16.0,
        )))),
        &[child],
    );
    let sized = b.sized(120.0, 120.0, deco);
    let root = b.scene(sized);
    assert_golden!("objects/decorated_box_foreground", b.render(root), SIZE, SIZE);
}

/// A 140 x 100 `clip` around a 180 x 180 orange child with a teal stripe
/// across it, which would overflow the clip on every side.
fn clip_scene(clip: impl RenderObject) -> Vec<u8> {
    let mut b = Builder::new();
    let stripe = b.swatch(180.0, 30.0, TEAL);
    let stripe_center = b.node(RenderPositionedBox::center(), &[stripe]);
    let fill = b.node(RenderColoredBox::new(ORANGE), &[stripe_center]);
    let big = b.sized(180.0, 180.0, fill);
    let overflow = b.node(
        RenderConstrainedOverflowBox::new()
            .with_width(Some(180.0), Some(180.0))
            .with_height(Some(180.0), Some(180.0)),
        &[big],
    );
    let clipped = b.node(clip, &[overflow]);
    let sized = b.sized(140.0, 100.0, clipped);
    let root = b.scene(sized);
    b.render(root)
}

#[test]
fn clip_rect() {
    assert_golden!(
        "objects/clip_rect",
        clip_scene(RenderClipRect::default()),
        SIZE,
        SIZE
    );
}

#[test]
fn clip_rrect() {
    let clip = RenderClipRRect::new(BorderRadius::circular(30.0), Clip::AntiAlias);
    assert_golden!("objects/clip_rrect", clip_scene(clip), SIZE, SIZE);
}

#[test]
fn clip_oval() {
    assert_golden!(
        "objects/clip_oval",
        clip_scene(RenderClipOval::default()),
        SIZE,
        SIZE
    );
}

#[test]
fn clip_path() {
    // A triangle pointing up, with its apex at the middle of the top edge.
    let triangle = |size: Size| {
        let mut p = Path::new();
        p.move_to(Offset::new(size.width / 2.0, 0.0))
            .line_to(Offset::new(size.width, size.height))
            .line_to(Offset::new(0.0, size.height))
            .close();
        p
    };
    let clip = RenderClipPath::new(triangle, Clip::AntiAlias);
    assert_golden!("objects/clip_path", clip_scene(clip), SIZE, SIZE);
}

#[test]
fn opacity_group() {
    // Two overlapping squares at half opacity as a group: where they overlap
    // only the top (blue) one shows, faded, with no red showing through.
    let mut b = Builder::new();
    let red = b.swatch(90.0, 90.0, Color::RED);
    let blue = b.swatch(90.0, 90.0, Color::BLUE);
    let stack = b.node(RenderStack::default(), &[red, blue]);
    let place = |b: &mut Builder, id, left, top| {
        b.tree.set_parent_data(
            id,
            StackParentData {
                left: Some(left),
                top: Some(top),
                ..StackParentData::default()
            },
        );
    };
    place(&mut b, red, 0.0, 0.0);
    place(&mut b, blue, 50.0, 50.0);
    let sized = b.sized(140.0, 140.0, stack);
    let faded = b.node(RenderOpacity::new(0.5), &[sized]);
    let root = b.scene(faded);
    assert_golden!("objects/opacity_group", b.render(root), SIZE, SIZE);
}

/// A 100 x 100 box with a thick top border, so its orientation shows,
/// transformed by `transform` about its center.
fn transform_scene(transform: Affine) -> Vec<u8> {
    let mut b = Builder::new();
    let deco = b.node(
        RenderDecoratedBox::background(BoxDecoration::new().with_color(TEAL).with_border(
            Border::all(BorderSide::new(Color::BLACK, 2.0)).with_top(BorderSide::new(Color::RED, 20.0)),
        )),
        &[],
    );
    let sized = b.sized(100.0, 100.0, deco);
    let transformed = b.node(
        RenderTransform::new(transform).with_alignment(Alignment::CENTER),
        &[sized],
    );
    let root = b.scene(transformed);
    b.render(root)
}

#[test]
fn transform_rotate_about_center() {
    let rgba = transform_scene(Affine::rotate(FRAC_PI_4));
    assert_golden!("objects/transform_rotate", rgba, SIZE, SIZE);
}

#[test]
fn transform_scale_about_center() {
    let rgba = transform_scene(Affine::scale(1.6, 0.6));
    assert_golden!("objects/transform_scale", rgba, SIZE, SIZE);
}

/// A 60 x 30 bordered child fitted into a 160 x 100 yellow box.
fn fitted_scene(fit: BoxFit) -> Vec<u8> {
    let mut b = Builder::new();
    let dot = b.node(
        RenderDecoratedBox::background(
            BoxDecoration::new()
                .with_color(ORANGE)
                .with_shape(BoxShape::Circle),
        ),
        &[],
    );
    let dot = b.sized(16.0, 16.0, dot);
    let dot = b.node(RenderPositionedBox::center(), &[dot]);
    let deco = b.node(
        RenderDecoratedBox::background(
            BoxDecoration::new()
                .with_color(TEAL)
                .with_border(Border::all(BorderSide::new(Color::BLACK, 4.0))),
        ),
        &[dot],
    );
    let child = b.sized(60.0, 30.0, deco);
    let fitted = b.node(
        RenderFittedBox::new(fit, Alignment::CENTER, Clip::HardEdge),
        &[child],
    );
    let sized = b.sized(160.0, 100.0, fitted);
    let back = b.node(RenderColoredBox::new(YELLOW), &[sized]);
    let root = b.scene(back);
    b.render(root)
}

#[test]
fn fitted_box_contain() {
    assert_golden!(
        "objects/fitted_box_contain",
        fitted_scene(BoxFit::Contain),
        SIZE,
        SIZE
    );
}

#[test]
fn fitted_box_cover() {
    assert_golden!(
        "objects/fitted_box_cover",
        fitted_scene(BoxFit::Cover),
        SIZE,
        SIZE
    );
}

#[test]
fn composition() {
    // Colored box > align (bottom right) > decorated box > padding > swatch.
    let mut b = Builder::new();
    let swatch = b.swatch(70.0, 40.0, TEAL);
    let padded = b.node(
        RenderPadding::new(EdgeInsets::ltrb(16.0, 12.0, 16.0, 12.0)),
        &[swatch],
    );
    let card = b.node(
        RenderDecoratedBox::background(
            BoxDecoration::new()
                .with_color(Color::WHITE)
                .with_border_radius(BorderRadius::circular(10.0))
                .with_border(Border::all(BorderSide::new(ORANGE, 3.0)))
                .with_shadow(BoxShadow::new(
                    Color::from_rgba8(0, 0, 0, 90),
                    Offset::new(4.0, 6.0),
                    0.0,
                    0.0,
                )),
        ),
        &[padded],
    );
    let align = b.node(RenderPositionedBox::new(Alignment::new(0.6, 0.6)), &[card]);
    let root = b.node(RenderColoredBox::new(PALE), &[align]);
    assert_golden!("objects/composition", b.render(root), SIZE, SIZE);
}

// ---- scrolling ----

/// Colors cycled through list items.
const CYCLE: [Color; 5] = [TEAL, ORANGE, GREEN, Color::BLUE, YELLOW];

impl Builder {
    /// A list item `extent` long on `axis_direction`'s axis in color `i`,
    /// followed by a 4 pixel gap. The cross extent comes from the sliver.
    fn list_item(&mut self, axis_direction: AxisDirection, i: usize, extent: f64) -> RenderId {
        let swatch = self.swatch(extent, extent, CYCLE[i % CYCLE.len()]);
        let gap = match axis_direction {
            AxisDirection::Down => EdgeInsets::ltrb(0.0, 0.0, 0.0, 4.0),
            AxisDirection::Up => EdgeInsets::ltrb(0.0, 4.0, 0.0, 0.0),
            AxisDirection::Right => EdgeInsets::ltrb(0.0, 0.0, 4.0, 0.0),
            AxisDirection::Left => EdgeInsets::ltrb(4.0, 0.0, 0.0, 0.0),
        };
        self.node(RenderPadding::new(gap), &[swatch])
    }

    /// Children for a multi-box sliver, tagged with their indices.
    fn indexed(&mut self, items: Vec<RenderId>) -> Vec<RenderId> {
        for (i, &id) in items.iter().enumerate() {
            self.tree.set_parent_data(id, SliverMultiBoxParentData::new(i));
        }
        items
    }

    /// A 160 x 160 viewport toward `axis_direction` at `offset` holding
    /// `sliver`, centered on the pale background.
    fn scroll_scene(&mut self, axis_direction: AxisDirection, offset: f64, sliver: RenderId) -> RenderId {
        let viewport = self.node(RenderViewport::new(axis_direction).with_offset(offset), &[sliver]);
        let sized = self.sized(160.0, 160.0, viewport);
        self.scene(sized)
    }
}

#[test]
fn scroll_vertical_list_mid_item() {
    // Items 40, 56, 72, 40, ... tall (plus a 4 pixel gap), scrolled 70:
    // the second item is cut 26 pixels into it at the top.
    let mut b = Builder::new();
    let items: Vec<RenderId> = (0..8)
        .map(|i| b.list_item(AxisDirection::Down, i, [40.0, 56.0, 72.0][i % 3]))
        .collect();
    let items = b.indexed(items);
    let list = b.node(RenderSliverList::new(Some(8), 50.0), &items);
    let root = b.scroll_scene(AxisDirection::Down, 70.0, list);
    assert_golden!("scroll/vertical_list_mid_item", b.render(root), SIZE, SIZE);
}

#[test]
fn scroll_horizontal_list() {
    // Items 60 wide with a 4 pixel gap inside, scrolled 30.
    let mut b = Builder::new();
    let items: Vec<RenderId> = (0..6)
        .map(|i| b.list_item(AxisDirection::Right, i, 56.0))
        .collect();
    let items = b.indexed(items);
    let list = b.node(RenderSliverFixedExtentList::new(60.0, Some(6)), &items);
    let root = b.scroll_scene(AxisDirection::Right, 30.0, list);
    assert_golden!("scroll/horizontal_list", b.render(root), SIZE, SIZE);
}

#[test]
fn scroll_grid() {
    // Three columns with 8 pixel gaps, square tiles, scrolled 40.
    let mut b = Builder::new();
    let tiles: Vec<RenderId> = (0..15)
        .map(|i| {
            let fill = b.node(RenderColoredBox::new(CYCLE[i % CYCLE.len()]), &[]);
            b.node(RenderPadding::new(EdgeInsets::all(0.0)), &[fill])
        })
        .collect();
    let tiles = b.indexed(tiles);
    let delegate = SliverGridDelegate::fixed_cross_axis_count(3).with_spacing(8.0, 8.0);
    let grid = b.node(RenderSliverGrid::new(delegate, Some(15)), &tiles);
    let root = b.scroll_scene(AxisDirection::Down, 40.0, grid);
    assert_golden!("scroll/grid", b.render(root), SIZE, SIZE);
}

#[test]
fn scroll_padded_sliver() {
    // A list inside 16 pixels of sliver padding (24 at the top), unscrolled.
    let mut b = Builder::new();
    let items: Vec<RenderId> = (0..5)
        .map(|i| b.list_item(AxisDirection::Down, i, 36.0))
        .collect();
    let items = b.indexed(items);
    let list = b.node(RenderSliverList::new(Some(5), 40.0), &items);
    let padded = b.node(
        RenderSliverPadding::new(EdgeInsets::ltrb(16.0, 24.0, 16.0, 16.0)),
        &[list],
    );
    let root = b.scroll_scene(AxisDirection::Down, 0.0, padded);
    assert_golden!("scroll/padded_sliver", b.render(root), SIZE, SIZE);
}

#[test]
fn scroll_reversed_list() {
    // Upward: item 0 (teal) at the bottom, scrolled 25 so it is cut at the
    // bottom edge.
    let mut b = Builder::new();
    let items: Vec<RenderId> = (0..6).map(|i| b.list_item(AxisDirection::Up, i, 44.0)).collect();
    let items = b.indexed(items);
    let list = b.node(RenderSliverList::new(Some(6), 48.0), &items);
    let root = b.scroll_scene(AxisDirection::Up, 25.0, list);
    assert_golden!("scroll/reversed_list", b.render(root), SIZE, SIZE);
}

const NAVY: Color = Color::from_rgba8(30, 40, 110, 255);

impl Builder {
    /// A 160 x 160 downward viewport holding a persistent header of `mode`
    /// (40 to 80 tall: navy with a yellow mark on its bottom edge) and a
    /// list of 10 items 36 tall, centered on the pale background. Returns
    /// the root and the viewport.
    fn header_scene(&mut self, mode: PersistentHeaderMode) -> (RenderId, RenderId) {
        let mark = self.swatch(24.0, 8.0, YELLOW);
        let bottom = self.node(RenderPositionedBox::new(Alignment::BOTTOM_CENTER), &[mark]);
        let fill = self.node(RenderColoredBox::new(NAVY), &[bottom]);
        let header = self.node(RenderSliverPersistentHeader::new(mode, 40.0, 80.0), &[fill]);
        let items: Vec<RenderId> = (0..10)
            .map(|i| self.list_item(AxisDirection::Down, i, 36.0))
            .collect();
        let items = self.indexed(items);
        let list = self.node(RenderSliverList::new(Some(10), 40.0), &items);
        let viewport = self.node(RenderViewport::new(AxisDirection::Down), &[header, list]);
        let sized = self.sized(160.0, 160.0, viewport);
        (self.scene(sized), viewport)
    }

    /// Lays out `root` at the image size, then scrolls `viewport` through
    /// `steps` (offset and user scroll direction, laying out after each),
    /// and renders the result.
    fn render_scrolled(
        mut self,
        root: RenderId,
        viewport: RenderId,
        steps: &[(f64, ScrollDirection)],
    ) -> Vec<u8> {
        let size = f64::from(SIZE);
        ok(self
            .tree
            .layout(root, BoxConstraints::tight(Size::new(size, size))));
        for &(offset, direction) in steps {
            self.tree
                .update::<RenderViewport>(viewport, |v| v.user_scroll_direction = direction);
            RenderViewport::set_offset(&mut self.tree, viewport, offset);
            ok(self.tree.flush_layout());
        }
        self.render(root)
    }
}

#[test]
fn scroll_pinned_header() {
    // Scrolled 120: the header has shrunk to its 40 pixel minimum (the mark
    // sits on its bottom edge) and stays at the top, and the list (starting
    // at 80) runs under it: item 1 (orange, at 0 to 40) is entirely behind
    // the header, item 2 (green) starts right below it.
    let mut b = Builder::new();
    let (root, viewport) = b.header_scene(PersistentHeaderMode::Pinned);
    let image = b.render_scrolled(root, viewport, &[(120.0, ScrollDirection::Reverse)]);
    assert_golden!("scroll/pinned_header", image, SIZE, SIZE);
}

#[test]
fn scroll_floating_header_reappears() {
    // Scrolled to 200 (the header is gone), then back to 150: the header
    // floats back in, laid out 50 tall (the mark sits on its bottom edge),
    // over the list. The list is at 70, so items 1 and 2 (orange, green)
    // are behind the header and item 3 (blue) starts right below it.
    let mut b = Builder::new();
    let (root, viewport) = b.header_scene(PersistentHeaderMode::Floating);
    let image = b.render_scrolled(
        root,
        viewport,
        &[
            (200.0, ScrollDirection::Reverse),
            (150.0, ScrollDirection::Forward),
        ],
    );
    assert_golden!("scroll/floating_header_reappears", image, SIZE, SIZE);
}

// ------------------------------------------------------------------ images

/// A `width` x `height` image split into quadrants: red top left, green
/// top right, blue bottom left, yellow bottom right. Any flip or rotation
/// shows.
fn quadrants(width: u32, height: u32) -> Image {
    let mut data = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let rgba = match (x < width / 2, y < height / 2) {
                (true, true) => [220, 30, 30, 255],
                (false, true) => [30, 170, 30, 255],
                (true, false) => [30, 60, 220, 255],
                (false, false) => [250, 210, 40, 255],
            };
            data.extend_from_slice(&rgba);
        }
    }
    ok(Image::new(width, height, data))
}

/// A 30 x 30 nine-patch source: 10-pixel red corners, blue edges and a
/// white middle.
fn nine_patch_source() -> Image {
    let mut data = Vec::new();
    for y in 0..30 {
        for x in 0..30 {
            let edge_x = !(10..20).contains(&x);
            let edge_y = !(10..20).contains(&y);
            let rgba = match (edge_x, edge_y) {
                (true, true) => [220, 30, 30, 255],
                (false, false) => [255, 255, 255, 255],
                _ => [30, 60, 220, 255],
            };
            data.extend_from_slice(&rgba);
        }
    }
    ok(Image::new(30, 30, data))
}

/// A 32 x 32 disc on a transparent background: white on the left half,
/// dark gray on the right.
fn disc() -> Image {
    let mut data = Vec::new();
    for y in 0..32 {
        for x in 0..32 {
            let (dx, dy) = (f64::from(x) - 15.5, f64::from(y) - 15.5);
            let rgba = if dx * dx + dy * dy > 15.0 * 15.0 {
                [0, 0, 0, 0]
            } else if x < 16 {
                [255, 255, 255, 255]
            } else {
                [60, 60, 60, 255]
            };
            data.extend_from_slice(&rgba);
        }
    }
    ok(Image::new(32, 32, data))
}

/// A crisp (nearest-neighbor) render image of `image`.
fn render_image(image: &Image) -> RenderImage {
    let mut object = RenderImage::new(Some(image.clone()));
    object.filter_quality = FilterQuality::None;
    object
}

/// Each object in its rectangle over a light gray cell, on the pale
/// background. `under` boxes are painted first, in black.
fn image_cells(cells: Vec<(RenderImage, Rect)>, under: &[Rect]) -> Vec<u8> {
    let mut b = Builder::new();
    let mut children = Vec::new();
    let mut place = |b: &mut Builder, id: RenderId, rect: Rect| {
        b.tree.set_parent_data(
            id,
            StackParentData {
                left: Some(rect.left),
                top: Some(rect.top),
                width: Some(rect.width()),
                height: Some(rect.height()),
                ..StackParentData::default()
            },
        );
        children.push(id);
    };
    for &rect in under {
        let id = b.node(RenderColoredBox::new(Color::BLACK), &[]);
        place(&mut b, id, rect);
    }
    for (object, rect) in cells {
        let cell = b.node(RenderColoredBox::new(Color::from_rgba8(200, 200, 205, 255)), &[]);
        place(&mut b, cell, rect);
        let id = b.node(object, &[]);
        place(&mut b, id, rect);
    }
    let stack = b.node(RenderStack::default(), &children);
    let root = b.node(RenderColoredBox::new(PALE), &[stack]);
    b.render(root)
}

/// The cell at `index` of a 3 x 3 grid of 56-pixel cells, 8 apart.
fn grid_cell(index: usize) -> Rect {
    let col = f64::from(u8::try_from(index % 3).unwrap_or(0));
    let row = f64::from(u8::try_from(index / 3).unwrap_or(0));
    Rect::from_ltwh(8.0 + col * 64.0, 8.0 + row * 64.0, 56.0, 56.0)
}

#[test]
fn image_fits() {
    // An 80 x 40 image in 56 x 56 cells, row by row: fill, contain, cover,
    // fit width, fit height, none, scale down.
    let source = quadrants(80, 40);
    let fits = [
        BoxFit::Fill,
        BoxFit::Contain,
        BoxFit::Cover,
        BoxFit::FitWidth,
        BoxFit::FitHeight,
        BoxFit::None,
        BoxFit::ScaleDown,
    ];
    let cells = fits
        .iter()
        .enumerate()
        .map(|(i, &fit)| {
            let mut object = render_image(&source);
            object.fit = Some(fit);
            (object, grid_cell(i))
        })
        .collect();
    assert_golden!("image/fits", image_cells(cells, &[]), SIZE, SIZE);
}

#[test]
fn image_alignments() {
    // A 24 x 12 image unscaled in each cell, at the nine alignments in
    // reading order: top left, top center, ..., bottom right.
    let source = quadrants(24, 12);
    let cells = (0..9)
        .map(|i| {
            let mut object = render_image(&source);
            object.fit = Some(BoxFit::None);
            let x = f64::from(u8::try_from(i % 3).unwrap_or(0)) - 1.0;
            let y = f64::from(u8::try_from(i / 3).unwrap_or(0)) - 1.0;
            object.alignment = Alignment::new(x, y);
            (object, grid_cell(i))
        })
        .collect();
    assert_golden!("image/alignments", image_cells(cells, &[]), SIZE, SIZE);
}

#[test]
fn image_flip_rtl() {
    // Top: plain, top left. Bottom: the same alignment with
    // match_text_direction in right-to-left text. As in Flutter, the
    // alignment's x is negated and then the whole box is mirrored, so the
    // image stays top left but is drawn mirrored (green on its left). A
    // widget that wants it at the start edge passes the resolved
    // `AlignmentDirectional::TOP_START`, which is top right in RTL.
    let source = quadrants(48, 24);
    let mut object = render_image(&source);
    object.fit = Some(BoxFit::None);
    object.alignment = Alignment::TOP_LEFT;
    object.match_text_direction = true;
    object.text_direction = Some(TextDirection::Rtl);
    let mut plain = render_image(&source);
    plain.fit = Some(BoxFit::None);
    plain.alignment = Alignment::TOP_LEFT;
    let cells = vec![
        (plain, Rect::from_ltwh(20.0, 20.0, 160.0, 70.0)),
        (object, Rect::from_ltwh(20.0, 110.0, 160.0, 70.0)),
    ];
    assert_golden!("image/flip_rtl", image_cells(cells, &[]), SIZE, SIZE);
}

#[test]
fn image_repeat() {
    // A 24 x 16 image tiled from its centered position: both ways on top,
    // horizontally only below.
    let source = quadrants(24, 16);
    let mut both = render_image(&source);
    both.repeat = ImageRepeat::Repeat;
    let mut x_only = render_image(&source);
    x_only.repeat = ImageRepeat::RepeatX;
    let cells = vec![
        (both, Rect::from_ltwh(8.0, 8.0, 184.0, 88.0)),
        (x_only, Rect::from_ltwh(8.0, 104.0, 184.0, 88.0)),
    ];
    assert_golden!("image/repeat", image_cells(cells, &[]), SIZE, SIZE);
}

#[test]
fn image_nine_patch() {
    // The 30 x 30 source stretched around its middle 10 x 10: corners stay
    // 10 x 10, edges stretch along one axis, the middle both ways.
    let source = nine_patch_source();
    let mut wide = render_image(&source);
    wide.center_slice = Some(Rect::from_ltrb(10.0, 10.0, 20.0, 20.0));
    let mut small = wide.clone();
    small.fit = Some(BoxFit::Fill);
    let cells = vec![
        (wide, Rect::from_ltwh(8.0, 8.0, 184.0, 110.0)),
        (small, Rect::from_ltwh(8.0, 130.0, 60.0, 60.0)),
    ];
    assert_golden!("image/nine_patch", image_cells(cells, &[]), SIZE, SIZE);
}

#[test]
fn image_tinted() {
    // The disc plain, tinted red with src-in (one flat red disc), and
    // multiplied by orange: the white half turns orange, the gray half dark
    // orange, and the transparent corners orange too, since multiply keeps
    // the source where the destination is transparent (Skia's formula
    // `s * (1 - da) + d * (1 - sa) + s * d`).
    let source = disc();
    let plain = render_image(&source);
    let mut src_in = render_image(&source);
    src_in.color = Some(Color::RED);
    let mut modulated = render_image(&source);
    modulated.color = Some(ORANGE);
    modulated.color_blend_mode = Some(BlendMode::Multiply);
    let cells = vec![
        (plain, grid_cell(3)),
        (src_in, grid_cell(4)),
        (modulated, grid_cell(5)),
    ];
    assert_golden!("image/tinted", image_cells(cells, &[]), SIZE, SIZE);
}

#[test]
fn image_opacity() {
    // The quadrant image at opacity 1, 0.5 and 0.25 over a black bar.
    let source = quadrants(56, 56);
    let cells = [1.0, 0.5, 0.25]
        .into_iter()
        .enumerate()
        .map(|(i, opacity)| {
            let mut object = render_image(&source);
            object.opacity = opacity;
            (object, grid_cell(3 + i))
        })
        .collect();
    assert_golden!(
        "image/opacity",
        image_cells(cells, &[Rect::from_ltwh(0.0, 90.0, 200.0, 20.0)]),
        SIZE,
        SIZE
    );
}
