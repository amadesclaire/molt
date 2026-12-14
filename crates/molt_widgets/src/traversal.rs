//! Focus traversal: a port of the parts of Flutter's `focus_traversal.dart`
//! that do not need text direction or scrolling: next/previous with
//! traversal groups, the reading-order and widget-order policies, and
//! directional focus.
//!
//! Text direction is taken as left-to-right throughout.

use std::cmp::Ordering;
use std::collections::HashMap;

use molt_core::{Offset, Rect};

use crate::focus::FocusId;
use crate::owner::BuildOwner;

/// A direction for directional focus. Flutter's `TraversalDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TraversalDirection {
    /// Toward the top of the screen.
    Up,
    /// Toward the right.
    Right,
    /// Toward the bottom.
    Down,
    /// Toward the left.
    Left,
}

/// What next/previous traversal does past the last or first member of a
/// focus scope. Flutter's `TraversalEdgeBehavior`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TraversalEdgeBehavior {
    /// Wrap around to the other end of the scope. The default, and what
    /// modal routes use, so focus stays inside a dialog.
    #[default]
    ClosedLoop,
    /// Move on in the enclosing scope, past this scope's members. Falls
    /// back to a closed loop when the enclosing scope is the root scope,
    /// as in Flutter.
    ParentScope,
    /// Stay on the edge member; the traversal reports no move.
    /// Flutter's `stop` (and `leaveFlutterView`, which has no platform
    /// to hand focus to here).
    Stop,
}

/// How a [`FocusTraversalGroup`](crate::FocusTraversalGroup) orders its
/// members for next/previous traversal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TraversalPolicy {
    /// Flutter's `ReadingOrderTraversalPolicy`: rows top to bottom (a row
    /// is the band of the topmost remaining node), left to right within a
    /// row. The default.
    #[default]
    ReadingOrder,
    /// Flutter's `WidgetOrderTraversalPolicy`: the order of the widgets in
    /// the tree.
    WidgetOrder,
}

fn rect_of(owner: &BuildOwner, id: FocusId) -> Rect {
    owner.focus_rect(id).unwrap_or(Rect::ZERO)
}

/// Flutter's `!a.intersect(b).isEmpty`.
fn overlaps(a: Rect, b: Rect) -> bool {
    !a.intersect(b).is_empty()
}

/// The traversal group `id` belongs to: the nearest group node at or
/// above it. Flutter's `FocusTraversalGroup._getGroupNode`.
fn group_of(owner: &BuildOwner, id: FocusId) -> Option<FocusId> {
    let focus = &owner.focus;
    std::iter::once(id)
        .chain(focus.nodes.ancestors(id))
        .find(|&n| focus.data(n).is_some_and(|d| d.policy.is_some()))
}

fn policy_of_group(owner: &BuildOwner, group: Option<FocusId>, default: TraversalPolicy) -> TraversalPolicy {
    group.and_then(|g| owner.focus.data(g)?.policy).unwrap_or(default)
}

/// The policy that applies to `id`.
pub(crate) fn policy_for(owner: &BuildOwner, id: FocusId) -> TraversalPolicy {
    policy_of_group(owner, group_of(owner, id), TraversalPolicy::default())
}

/// The descendants of `scope` that traversal sees, in tree order:
/// children of nodes with `descendants_are_traversable` off are hidden.
fn scope_descendants(owner: &BuildOwner, scope: FocusId) -> Vec<FocusId> {
    let focus = &owner.focus;
    focus
        .nodes
        .descendants(scope)
        .skip(1)
        .filter(|&n| {
            focus
                .nodes
                .ancestors(n)
                .take_while(|&a| a != scope)
                .all(|a| focus.data(a).is_some_and(|d| d.descendants_are_traversable))
        })
        .collect()
}

/// Flutter's `traversalDescendants`.
fn traversal_descendants(owner: &BuildOwner, scope: FocusId) -> Vec<FocusId> {
    scope_descendants(owner, scope)
        .into_iter()
        .filter(|&n| owner.focus.can_traverse_to(n))
        .collect()
}

fn sort_members(owner: &BuildOwner, policy: TraversalPolicy, members: Vec<FocusId>) -> Vec<FocusId> {
    match policy {
        TraversalPolicy::WidgetOrder => members,
        TraversalPolicy::ReadingOrder => reading_order(owner, members),
    }
}

/// Flutter's `ReadingOrderTraversalPolicy.sortDescendants` for
/// left-to-right text.
fn reading_order(owner: &BuildOwner, members: Vec<FocusId>) -> Vec<FocusId> {
    if members.len() <= 1 {
        return members;
    }
    let mut unplaced: Vec<(FocusId, Rect)> = members.into_iter().map(|n| (n, rect_of(owner, n))).collect();
    let mut sorted = Vec::with_capacity(unplaced.len());
    while !unplaced.is_empty() {
        let index = pick_next(&mut unplaced);
        sorted.push(unplaced.remove(index).0);
    }
    sorted
}

/// Flutter's `_pickNext`: the topmost node, or if others share its band,
/// the leftmost of the band. Sorts `candidates` by top (stably) and
/// returns the index of the pick.
fn pick_next(candidates: &mut [(FocusId, Rect)]) -> usize {
    candidates.sort_by(|a, b| a.1.top.partial_cmp(&b.1.top).unwrap_or(Ordering::Equal));
    let topmost = candidates[0].1;
    let band = Rect::from_ltrb(f64::NEG_INFINITY, topmost.top, f64::INFINITY, topmost.bottom);
    let in_band: Vec<usize> = (0..candidates.len())
        .filter(|&i| overlaps(candidates[i].1, band))
        .collect();
    if in_band.len() <= 1 {
        return 0;
    }
    in_band
        .into_iter()
        .min_by(|&a, &b| {
            candidates[a]
                .1
                .left
                .partial_cmp(&candidates[b].1.left)
                .unwrap_or(Ordering::Equal)
        })
        .unwrap_or(0)
}

/// Appends the members of group `key` in order, descending into member
/// groups. Flutter's `visitGroups`.
fn visit(
    key: Option<FocusId>,
    groups: &HashMap<Option<FocusId>, Vec<FocusId>>,
    keys: &[Option<FocusId>],
    out: &mut Vec<FocusId>,
    depth: usize,
) {
    let Some(members) = groups.get(&key) else {
        return;
    };
    for &member in members {
        if depth < 64 && keys.contains(&Some(member)) {
            visit(Some(member), groups, keys, out, depth + 1);
        } else {
            out.push(member);
        }
    }
}

/// Flutter's `_sortAllDescendants`: the focusable descendants of `scope`
/// in traversal order, each traversal group sorted by its own policy and
/// kept together.
pub(crate) fn sort_all_descendants(owner: &BuildOwner, scope: FocusId, current: FocusId) -> Vec<FocusId> {
    let focus = &owner.focus;
    let default = policy_for(owner, current);
    let scope_group = group_of(owner, scope);
    let mut order: Vec<Option<FocusId>> = Vec::new();
    let mut groups: HashMap<Option<FocusId>, Vec<FocusId>> = HashMap::new();
    let mut add = |key: Option<FocusId>, node: FocusId| {
        if !groups.contains_key(&key) {
            order.push(key);
        }
        groups.entry(key).or_default().push(node);
    };
    for node in scope_descendants(owner, scope) {
        let group = group_of(owner, node);
        if group == Some(node) {
            // Group nodes join their parent group, so that a group is
            // sorted as one member of the group around it.
            let parent = focus.nodes.parent(node).and_then(|p| group_of(owner, p));
            add(parent, node);
            continue;
        }
        if focus.can_request_focus(node) && focus.data(node).is_some_and(|d| !d.skip_traversal) {
            add(group, node);
        }
    }
    let group_keys: Vec<Option<FocusId>> = order.clone();
    for key in &order {
        if let Some(members) = groups.remove(key) {
            let policy = policy_of_group(owner, *key, default);
            groups.insert(*key, sort_members(owner, policy, members));
        }
    }
    let mut sorted = Vec::new();
    if groups.contains_key(&scope_group) {
        visit(scope_group, &groups, &group_keys, &mut sorted, 0);
    }
    sorted.retain(|&n| {
        (n == current || focus.can_request_focus(n)) && focus.data(n).is_some_and(|d| !d.skip_traversal)
    });
    sorted
}

/// Flutter's `findFirstFocus` (or `findLastFocus` with `from_end`).
fn find_first_focus(owner: &BuildOwner, current: FocusId, from_end: bool) -> FocusId {
    let focus = &owner.focus;
    let Some(scope) = focus.nearest_scope(current) else {
        return current;
    };
    let mut candidate = focus.focused_child(scope);
    if candidate.is_none() {
        let sorted: Vec<FocusId> = sort_all_descendants(owner, scope, current)
            .into_iter()
            .filter(|&n| focus.can_traverse_to(n))
            .collect();
        candidate = if from_end {
            sorted.last().copied()
        } else {
            sorted.first().copied()
        };
    }
    candidate.unwrap_or(current)
}

/// Flutter's `_moveFocus` with the default `closedLoop` edge behavior.
pub(crate) fn move_focus(owner: &mut BuildOwner, current: FocusId, forward: bool) -> bool {
    let Some(scope) = owner.focus.nearest_scope(current) else {
        return false;
    };
    let Some(focused) = owner.focus.focused_child(scope) else {
        let first = find_first_focus(owner, current, !forward);
        owner.focus.request_focus(first);
        return true;
    };
    let sorted = sort_all_descendants(owner, scope, focused);
    let (Some(&first), Some(&last)) = (sorted.first(), sorted.last()) else {
        return false;
    };
    if (forward && focused == last) || (!forward && focused == first) {
        let behavior = owner
            .focus
            .data(scope)
            .map_or(TraversalEdgeBehavior::ClosedLoop, |d| d.traversal_edge_behavior);
        let target = match behavior {
            TraversalEdgeBehavior::Stop => return false,
            TraversalEdgeBehavior::ParentScope => leave_scope(owner, scope, focused, forward),
            TraversalEdgeBehavior::ClosedLoop => None,
        };
        let wrap = if forward { first } else { last };
        owner.focus.request_focus(target.unwrap_or(wrap));
        return true;
    }
    let ordered: Vec<FocusId> = if forward {
        sorted
    } else {
        sorted.into_iter().rev().collect()
    };
    let next = ordered
        .windows(2)
        .find(|pair| pair[0] == focused)
        .map(|pair| pair[1]);
    match next {
        Some(node) => {
            owner.focus.request_focus(node);
            true
        }
        None => false,
    }
}

/// The member of the scope enclosing `scope` that comes after (or before)
/// `scope`'s members, seen from `focused`, wrapping around in the
/// enclosing scope. `None` when the enclosing scope is the root scope (a
/// closed loop then, as in Flutter) or has no member outside `scope`.
fn leave_scope(owner: &BuildOwner, scope: FocusId, focused: FocusId, forward: bool) -> Option<FocusId> {
    let focus = &owner.focus;
    let parent = focus.enclosing_scope(scope)?;
    if parent == focus.root {
        return None;
    }
    let mut order = sort_all_descendants(owner, parent, focused);
    if !forward {
        order.reverse();
    }
    let inside = |n: FocusId| focus.nodes.is_ancestor_or_self(scope, n);
    let at = order.iter().position(|&n| n == focused)?;
    order[at + 1..]
        .iter()
        .chain(&order[..at])
        .copied()
        .find(|&n| !inside(n) && focus.can_traverse_to(n) && !focus.data(n).is_some_and(|d| d.is_scope))
}

fn cmp_f64(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

fn vertical_cmp(target: Offset, a: Offset, b: Offset) -> Ordering {
    cmp_f64((a.dy - target.dy).abs(), (b.dy - target.dy).abs())
}

fn horizontal_cmp(target: Offset, a: Offset, b: Offset) -> Ordering {
    cmp_f64((a.dx - target.dx).abs(), (b.dx - target.dx).abs())
}

fn closest_edge(target: f64, low: f64, high: f64) -> f64 {
    if (target - low).abs() < (target - high).abs() {
        low
    } else {
        high
    }
}

/// Flutter's `findFirstFocusInDirection`.
fn first_in_direction(
    owner: &BuildOwner,
    current: FocusId,
    direction: TraversalDirection,
) -> Option<FocusId> {
    let scope = owner.focus.nearest_scope(current)?;
    let mut nodes: Vec<(FocusId, Rect)> = traversal_descendants(owner, scope)
        .into_iter()
        .map(|n| (n, rect_of(owner, n)))
        .collect();
    nodes.sort_by(|(_, a), (_, b)| match direction {
        TraversalDirection::Down => cmp_f64(a.top, b.top),
        TraversalDirection::Up => cmp_f64(b.bottom, a.bottom),
        TraversalDirection::Right => cmp_f64(a.left, b.left),
        TraversalDirection::Left => cmp_f64(b.right, a.right),
    });
    nodes.first().map(|&(n, _)| n)
}

/// Flutter's `DirectionalFocusTraversalPolicyMixin.inDirection`, without
/// the per-scope history of directional moves and without the scrollable
/// filtering.
pub(crate) fn in_direction(owner: &mut BuildOwner, current: FocusId, direction: TraversalDirection) -> bool {
    let Some(scope) = owner.focus.nearest_scope(current) else {
        return false;
    };
    let Some(focused) = owner.focus.focused_child(scope) else {
        let first = first_in_direction(owner, current, direction).unwrap_or(current);
        owner.focus.request_focus(first);
        return true;
    };
    let target = rect_of(owner, focused);
    let center = target.center();
    let candidates: Vec<(FocusId, Rect)> = traversal_descendants(owner, scope)
        .into_iter()
        .map(|n| (n, rect_of(owner, n)))
        .filter(|&(n, r)| n != focused && r != target)
        .collect();
    let vertical = matches!(direction, TraversalDirection::Up | TraversalDirection::Down);
    // `_sortAndFilterVertically` / `_sortAndFilterHorizontally`.
    let mut eligible: Vec<(FocusId, Rect)> = candidates
        .into_iter()
        .filter(|(_, r)| match direction {
            TraversalDirection::Up => r.center().dy <= target.top,
            TraversalDirection::Down => r.center().dy >= target.bottom,
            TraversalDirection::Left => r.center().dx <= target.left,
            TraversalDirection::Right => r.center().dx >= target.right,
        })
        .collect();
    if eligible.is_empty() {
        return false;
    }
    if vertical {
        eligible.sort_by(|a, b| cmp_f64(a.1.center().dy, b.1.center().dy));
    } else {
        eligible.sort_by(|a, b| cmp_f64(a.1.center().dx, b.1.center().dx));
    }
    if matches!(direction, TraversalDirection::Up | TraversalDirection::Left) {
        eligible.reverse();
    }
    let band = if vertical {
        Rect::from_ltrb(target.left, f64::NEG_INFINITY, target.right, f64::INFINITY)
    } else {
        Rect::from_ltrb(f64::NEG_INFINITY, target.top, f64::INFINITY, target.bottom)
    };
    let mut in_band: Vec<(FocusId, Rect)> = eligible
        .iter()
        .copied()
        .filter(|&(_, r)| overlaps(r, band))
        .collect();
    let found = if in_band.is_empty() {
        // Only out-of-band targets: closest edge across the band first.
        eligible.sort_by(|(_, a), (_, b)| {
            if vertical {
                let ea = closest_edge(center.dx, a.left, a.right);
                let eb = closest_edge(center.dx, b.left, b.right);
                cmp_f64((ea - center.dx).abs(), (eb - center.dx).abs())
                    .then_with(|| vertical_cmp(center, a.center(), b.center()))
            } else {
                let ea = closest_edge(center.dy, a.top, a.bottom);
                let eb = closest_edge(center.dy, b.top, b.bottom);
                cmp_f64((ea - center.dy).abs(), (eb - center.dy).abs())
                    .then_with(|| horizontal_cmp(center, a.center(), b.center()))
            }
        });
        eligible.first().map(|&(n, _)| n)
    } else {
        in_band.sort_by(|(_, a), (_, b)| {
            if vertical {
                vertical_cmp(center, a.center(), b.center())
                    .then_with(|| horizontal_cmp(center, a.center(), b.center()))
            } else {
                horizontal_cmp(center, a.center(), b.center())
                    .then_with(|| vertical_cmp(center, a.center(), b.center()))
            }
        });
        in_band.first().map(|&(n, _)| n)
    };
    match found {
        Some(node) => {
            owner.focus.request_focus(node);
            true
        }
        None => false,
    }
}
