//! [`RenderTree::debug_dump`], a readable picture of a subtree's layout state.

use std::fmt::Write;

use molt_core::BoxConstraints;

use crate::object::RenderObject;
use crate::sliver::{SliverConstraints, SliverGeometry};
use crate::tree::{RenderId, RenderTree};

/// `name` without its module path. Generic arguments keep theirs.
/// `v` rounded to nine decimals, without a negative zero, so rotations
/// print `0` rather than `6.123233995736766e-17`.
fn tidy(v: f64) -> f64 {
    let rounded = (v * 1e9).round() / 1e9;
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn short_name(name: &str) -> &str {
    let generics = name.find('<').unwrap_or(name.len());
    match name[..generics].rfind("::") {
        Some(i) => &name[i + 2..],
        None => name,
    }
}

/// `w=10, h=20` for tight axes, `0<=w<=100` for the others.
fn describe_constraints(c: BoxConstraints) -> String {
    let axis = |name: &str, min: f64, max: f64| {
        if min == max {
            format!("{name}={min}")
        } else {
            format!("{min}<={name}<={max}")
        }
    };
    format!(
        "({}, {})",
        axis("w", c.min_width, c.max_width),
        axis("h", c.min_height, c.max_height)
    )
}

/// The sliver constraints fields that matter most when debugging.
fn describe_sliver_constraints(c: &SliverConstraints) -> String {
    format!(
        "({:?}, scroll_offset={}, remaining_paint={}, cross={}, remaining_cache={}, cache_origin={})",
        c.effective_axis_direction(),
        c.scroll_offset,
        c.remaining_paint_extent,
        c.cross_axis_extent,
        c.remaining_cache_extent,
        c.cache_origin
    )
}

/// The geometry fields, with flags only when set.
fn describe_sliver_geometry(g: &SliverGeometry) -> String {
    if let Some(correction) = g.scroll_offset_correction {
        return format!("(correction={correction})");
    }
    let mut out = format!(
        "(scroll={}, paint={}, layout={}, max_paint={}, cache={}",
        g.scroll_extent, g.paint_extent, g.layout_extent, g.max_paint_extent, g.cache_extent
    );
    if g.hit_test_extent != g.paint_extent {
        let _ = write!(out, ", hit_test={}", g.hit_test_extent);
    }
    if g.paint_origin != 0.0 {
        let _ = write!(out, ", paint_origin={}", g.paint_origin);
    }
    if g.visible {
        out.push_str(", visible");
    }
    if g.has_visual_overflow {
        out.push_str(", overflow");
    }
    out.push(')');
    out
}

impl RenderTree {
    /// An indented picture of the subtree at `root`, one line per node, two
    /// spaces per level, for debugging and tests.
    ///
    /// Each line holds the node's [`debug_name`](crate::RenderObject::debug_name)
    /// shortened to its last path segment, its size, offset and last
    /// constraints (`-` if never laid out), then the flags that apply in
    /// brackets. A node laid out as a sliver shows its sliver constraints and
    /// `geometry=(scroll=.., paint=.., layout=.., max_paint=.., cache=..)`
    /// instead of box constraints, plus `visible` and `overflow` when set.
    /// The flags are: `needs-layout`, `needs-paint`, `relayout-boundary`,
    /// `repaint-boundary`. A node whose parent paints it through more than
    /// a translation by its offset (see
    /// [`child_paint_transform`](crate::RenderObject::child_paint_transform))
    /// also shows `transform=[a, b, c, d, e, f]`, its full transform to the
    /// parent (rounded to nine decimals), before the flags. For example:
    ///
    /// ```text
    /// RenderPadding size=14x26 offset=(0, 0) constraints=(0<=w<=100, 0<=h<=100) [relayout-boundary]
    ///   Leaf size=10x20 offset=(1, 2) constraints=(0<=w<=96, 0<=h<=94)
    /// ```
    ///
    /// Empty for a stale id.
    pub fn debug_dump(&self, root: RenderId) -> String {
        let mut out = String::new();
        if !self.tree.contains(root) {
            return out;
        }
        let mut stack = vec![(root, 0_usize)];
        while let Some((id, depth)) = stack.pop() {
            let Some(node) = self.tree.get(id) else {
                continue;
            };
            let name = node
                .object
                .as_deref()
                .map_or("<object out>", |o| short_name(o.debug_name()));
            let (size, constraints) = match (node.constraints, node.sliver_constraints) {
                (Some(c), _) => (
                    format!("{}x{}", node.size.width, node.size.height),
                    describe_constraints(c),
                ),
                (None, Some(c)) => (
                    format!("{}x{}", node.size.width, node.size.height),
                    format!(
                        "{} geometry={}",
                        describe_sliver_constraints(&c),
                        describe_sliver_geometry(&node.sliver_geometry)
                    ),
                ),
                (None, None) => ("-".to_owned(), "-".to_owned()),
            };
            let mut flags = Vec::new();
            if node.needs_layout {
                flags.push("needs-layout");
            }
            if node.needs_paint {
                flags.push("needs-paint");
            }
            if node.relayout_boundary == Some(id) {
                flags.push("relayout-boundary");
            }
            if node
                .object
                .as_deref()
                .is_some_and(RenderObject::is_repaint_boundary)
            {
                flags.push("repaint-boundary");
            }
            let _ = write!(
                out,
                "{:indent$}{name} size={size} offset=({}, {}) constraints={constraints}",
                "",
                node.offset.dx,
                node.offset.dy,
                indent = depth * 2
            );
            // A parent that paints this node through more than its offset
            // (a scale, rotation, fractional translation or the like).
            if let Some(transform) = self.child_paint_transform(id)
                && transform.is_translation() != Some(node.offset)
            {
                let [a, b, c, d, e, f] = transform.coeffs().map(tidy);
                let _ = write!(out, " transform=[{a}, {b}, {c}, {d}, {e}, {f}]");
            }
            if !flags.is_empty() {
                let _ = write!(out, " [{}]", flags.join(", "));
            }
            out.push('\n');
            stack.extend(self.tree.children(id).rev().map(|c| (c, depth + 1)));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use molt_core::{EdgeInsets, Size};

    use super::*;
    use crate::test_support::TextLike;
    use crate::{RenderPadding, RenderRepaintBoundary};

    #[test]
    fn dumps_an_indented_tree() {
        let mut t = RenderTree::new();
        let root = t.insert(RenderRepaintBoundary::new());
        let pad = t.insert(RenderPadding::new(EdgeInsets::ltrb(1.0, 2.0, 3.0, 4.0)));
        let leaf = t.insert(TextLike::new(10.0, 1.0, 20.0));
        // The boundary only lays out its first child, so this one never is.
        let extra = t.insert(TextLike::new(10.0, 1.0, 20.0));
        t.append_child(root, pad).unwrap();
        t.append_child(pad, leaf).unwrap();
        t.append_child(root, extra).unwrap();
        t.layout(root, BoxConstraints::loose(Size::new(100.0, 100.0)))
            .unwrap();
        assert_eq!(
            t.debug_dump(root),
            "RenderRepaintBoundary size=14x26 offset=(0, 0) constraints=(0<=w<=100, 0<=h<=100) \
             [needs-paint, relayout-boundary, repaint-boundary]\n  \
             RenderPadding size=14x26 offset=(0, 0) constraints=(0<=w<=100, 0<=h<=100) [needs-paint]\n    \
             TextLike size=10x20 offset=(1, 2) constraints=(0<=w<=96, 0<=h<=94) [needs-paint]\n  \
             TextLike size=- offset=(0, 0) constraints=- [needs-layout, needs-paint]\n"
        );

        let lone = t.insert(TextLike::new(1.0, 1.0, 1.0));
        t.layout(lone, BoxConstraints::tight(Size::new(5.5, 6.0)))
            .unwrap();
        t.flush_paint(lone).unwrap();
        assert_eq!(
            t.debug_dump(lone),
            "TextLike size=5.5x6 offset=(0, 0) constraints=(w=5.5, h=6) [relayout-boundary]\n"
        );
        t.remove_subtree(lone).unwrap();
        assert_eq!(t.debug_dump(lone), "");
    }

    #[test]
    fn short_names() {
        assert_eq!(
            short_name("molt_render::objects::padding::RenderPadding"),
            "RenderPadding"
        );
        assert_eq!(short_name("Plain"), "Plain");
        assert_eq!(short_name("a::b::Gen<c::D>"), "Gen<c::D>");
    }
}
