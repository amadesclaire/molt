//! Traversal order of siblings: Flutter's default geometric order
//! (`_childrenInDefaultOrder`) followed by sort keys.

use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

use molt_core::{Affine, Offset, Rect, TextDirection};

use crate::types::OrdinalSortKey;

/// What the sort needs to know about one child.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SortItem<'a> {
    /// The child's rect in its own coordinates.
    pub rect: Rect,
    /// The child's transform to the parent's coordinates.
    pub transform: Affine,
    /// The child's sort key.
    pub sort_key: Option<&'a OrdinalSortKey>,
}

impl SortItem<'_> {
    fn point(&self, p: Offset) -> Offset {
        self.transform.transform_point(p)
    }
}

/// Indices of `items` (given in paint order) in traversal order.
///
/// With a text direction, the children are first put in geometric order:
/// split into vertical groups of overlapping vertical extents (top to
/// bottom), each group into horizontal groups (start to end for the
/// direction), and overlapping knots ordered by their centers. Without one
/// the paint order is kept. Then runs of adjacent children whose sort keys
/// are compatible (both absent, or both present with the same name) are
/// sorted by key, keeping the geometric order for ties and for runs without
/// keys. Mirrors Flutter's `_childrenInTraversalOrder`.
pub(crate) fn traversal_order(items: &[SortItem<'_>], direction: Option<TextDirection>) -> Vec<usize> {
    let default: Vec<usize> = match direction {
        Some(dir) => default_order(items, dir),
        None => (0..items.len()).collect(),
    };
    let key = |i: usize| items.get(i).and_then(|item| item.sort_key);
    let compatible = |a: Option<&OrdinalSortKey>, b: Option<&OrdinalSortKey>| match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => x.name == y.name,
        _ => false,
    };
    let mut out = Vec::with_capacity(default.len());
    let mut group: Vec<usize> = Vec::new();
    let flush = |group: &mut Vec<usize>, out: &mut Vec<usize>| {
        if group.first().and_then(|&i| key(i)).is_some() {
            group.sort_by(|&a, &b| match (key(a), key(b)) {
                (Some(x), Some(y)) => x.compare(y),
                _ => std::cmp::Ordering::Equal,
            });
        }
        out.append(group);
    };
    let mut previous: Option<usize> = None;
    for &i in &default {
        if let Some(p) = previous
            && !compatible(key(i), key(p))
        {
            flush(&mut group, &mut out);
        }
        group.push(i);
        previous = Some(i);
    }
    flush(&mut group, &mut out);
    out
}

struct BoxEdge {
    offset: f64,
    leading: bool,
    item: usize,
}

/// Splits `nodes` into groups whose extents along one axis overlap.
/// Returns `(start offset, members)` pairs sorted by start.
fn groups(items: &[SortItem<'_>], nodes: &[usize], axis: impl Fn(Offset) -> f64) -> Vec<(f64, Vec<usize>)> {
    let mut edges = Vec::with_capacity(nodes.len() * 2);
    for &i in nodes {
        let Some(item) = items.get(i) else { continue };
        // Shrinking by a small delta keeps touching rects apart.
        let r = item.rect.deflate(0.1);
        edges.push(BoxEdge {
            offset: axis(item.point(r.top_left())),
            leading: true,
            item: i,
        });
        edges.push(BoxEdge {
            offset: axis(item.point(r.bottom_right())),
            leading: false,
            item: i,
        });
    }
    edges.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    let mut out: Vec<(f64, Vec<usize>)> = Vec::new();
    let mut group: Option<(f64, Vec<usize>)> = None;
    let mut depth: i64 = 0;
    for edge in edges {
        if edge.leading {
            depth += 1;
            group
                .get_or_insert_with(|| (edge.offset, Vec::new()))
                .1
                .push(edge.item);
        } else {
            depth -= 1;
        }
        if depth == 0
            && let Some(g) = group.take()
        {
            out.push(g);
        }
    }
    // Transforms that flip an axis can leave a group open. Keep its nodes.
    if let Some(g) = group.take() {
        out.push(g);
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn default_order(items: &[SortItem<'_>], dir: TextDirection) -> Vec<usize> {
    let all: Vec<usize> = (0..items.len()).collect();
    groups(items, &all, |p| p.dy)
        .into_iter()
        .flat_map(|(_, nodes)| within_vertical_group(items, &nodes, dir))
        .collect()
}

fn within_vertical_group(items: &[SortItem<'_>], nodes: &[usize], dir: TextDirection) -> Vec<usize> {
    let mut horizontal = groups(items, nodes, |p| p.dx);
    if dir == TextDirection::Rtl {
        horizontal.reverse();
    }
    horizontal
        .into_iter()
        .flat_map(|(_, nodes)| within_knot(items, nodes, dir))
        .collect()
}

/// Orders nodes whose rects overlap in both directions by the direction
/// from one center to another. Port of `sortedWithinKnot`.
fn within_knot(items: &[SortItem<'_>], nodes: Vec<usize>, dir: TextDirection) -> Vec<usize> {
    if nodes.len() <= 1 {
        return nodes;
    }
    let center = |i: usize| items.get(i).map_or(Offset::ZERO, |it| it.point(it.rect.center()));
    let top_left = |i: usize| {
        items
            .get(i)
            .map_or(Offset::ZERO, |it| it.point(it.rect.top_left()))
    };
    let mut edges: HashMap<usize, usize> = HashMap::new();
    for &a in &nodes {
        let ca = center(a);
        for &b in &nodes {
            if a == b || edges.get(&b) == Some(&a) {
                continue;
            }
            let delta = center(b) - ca;
            let direction = delta.dy.atan2(delta.dx);
            let forward = match dir {
                TextDirection::Ltr => (-PI / 4.0 < direction) && (direction < 3.0 * PI / 4.0),
                // Same as `direction < -3pi/4 || direction > 3pi/4`, false for NaN.
                TextDirection::Rtl => direction.abs() > 3.0 * PI / 4.0,
            };
            if forward {
                edges.insert(a, b);
            }
        }
    }
    let mut starts = nodes.clone();
    starts.sort_by(|&a, &b| {
        let (ta, tb) = (top_left(a), top_left(b));
        tb.dy.total_cmp(&ta.dy).then(tb.dx.total_cmp(&ta.dx))
    });
    let mut sorted = Vec::with_capacity(nodes.len());
    let mut visited = HashSet::new();
    for start in starts {
        // Iterative form of Flutter's recursive `search`: follow the edge
        // chain, then emit it deepest first.
        let mut chain = Vec::new();
        let mut current = Some(start);
        while let Some(id) = current {
            if !visited.insert(id) {
                break;
            }
            chain.push(id);
            current = edges.get(&id).copied();
        }
        sorted.extend(chain.into_iter().rev());
    }
    sorted.reverse();
    sorted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(l: f64, t: f64, w: f64, h: f64) -> SortItem<'static> {
        SortItem {
            rect: Rect::from_ltwh(0.0, 0.0, w, h),
            transform: Affine::translate(Offset::new(l, t)),
            sort_key: None,
        }
    }

    #[test]
    fn no_direction_keeps_paint_order() {
        let items = [item(100.0, 0.0, 10.0, 10.0), item(0.0, 0.0, 10.0, 10.0)];
        assert_eq!(traversal_order(&items, None), [0, 1]);
    }

    #[test]
    fn overlapping_knot_orders_by_centers() {
        // Two overlapping boxes, the second to the right and slightly lower.
        let items = [item(20.0, 5.0, 40.0, 40.0), item(0.0, 0.0, 40.0, 40.0)];
        assert_eq!(traversal_order(&items, Some(TextDirection::Ltr)), [1, 0]);
        assert_eq!(traversal_order(&items, Some(TextDirection::Rtl)), [0, 1]);
    }

    #[test]
    fn flipped_transform_does_not_panic() {
        let items = [
            SortItem {
                rect: Rect::from_ltwh(0.0, 0.0, 10.0, 10.0),
                transform: Affine::scale(1.0, -1.0),
                sort_key: None,
            },
            item(0.0, 50.0, 10.0, 10.0),
            item(f64::NAN, 0.0, 10.0, 10.0),
        ];
        let mut order = traversal_order(&items, Some(TextDirection::Ltr));
        order.sort_unstable();
        assert_eq!(order, [0, 1, 2]);
    }
}
