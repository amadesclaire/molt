//! Render-tree transforms the input layer needs: the global-to-local
//! transform of a hit test entry (Flutter's `HitTestEntry.transform`) and
//! the transform and global rectangle of a render object (Flutter's
//! `RenderObject.getTransformTo` plus `MatrixUtils.transformRect`).
//!
//! Everything goes through the render tree's general hooks: hit test
//! entries carry the transform recorded during the hit test
//! ([`HitTestResult::transform`]), and other transforms are the product of
//! every [`child_paint_transform`](molt_render::RenderObject::child_paint_transform)
//! above a node ([`RenderTree::transform_to_ancestor`]). So any render
//! object that transforms its children, the built-in ones, this crate's and
//! user-written ones, is honoured the same way.

use molt_core::{Affine, Offset, Rect};
use molt_render::{HitTestEntry, HitTestResult, RenderId, RenderTree};

/// The transform from `id`'s local coordinates to the root's, through every
/// paint transform above it, like Flutter's `getTransformTo(null)`.
pub(crate) fn local_to_global(tree: &RenderTree, id: RenderId) -> Affine {
    tree.transform_to_ancestor(id, None)
}

/// The global-to-local transform of the hit test entry at `index` of
/// `result`, hit at `global`.
///
/// This is the transform the render tree recorded while hit testing, so
/// it includes every transform the objects on the way applied to the
/// position, the same as Flutter's `HitTestEntry.transform`. Entries pushed
/// from outside the hit test have none recorded; for those the translation
/// is solved from the entry's local position, which is exact for anything
/// that only translates.
pub(crate) fn hit_entry_transform(result: &HitTestResult, index: usize, global: Offset) -> Affine {
    if let Some(transform) = result.transform(index) {
        return transform;
    }
    let Some(entry) = result.entries.get(index) else {
        return Affine::IDENTITY;
    };
    solved_translation(entry, global)
}

/// The translation that maps `global` to the entry's local position.
fn solved_translation(entry: &HitTestEntry, global: Offset) -> Affine {
    Affine::translate(entry.local_position - global)
}

/// The bounding box of `id` in root coordinates, through paint transforms.
/// [`RenderTree::global_rect`] asks every render object for its child
/// paint transform, so composited followers and any custom transforming
/// object count too.
pub(crate) fn global_rect(tree: &RenderTree, id: RenderId) -> Option<Rect> {
    tree.global_rect(id)
}

#[cfg(test)]
mod tests {
    use molt_core::{BoxConstraints, Size};
    use molt_render::{RenderConstrainedBox, RenderTransform};

    use super::*;

    #[test]
    fn scaled_entries_get_a_scaling_transform() {
        let mut t = RenderTree::new();
        let root = t.insert(RenderTransform::new(Affine::scale(2.0, 2.0)));
        let leaf = t.insert(RenderConstrainedBox::new(BoxConstraints::tight(Size::new(
            10.0, 10.0,
        ))));
        t.append_child(root, leaf).unwrap();
        t.layout(root, BoxConstraints::loose(Size::new(100.0, 100.0)))
            .unwrap();
        let result = t.hit_test(root, Offset::new(6.0, 8.0));
        let index = result.entries.iter().position(|e| e.id == leaf).unwrap();
        let m = hit_entry_transform(&result, index, Offset::new(6.0, 8.0));
        assert_eq!(m.transform_point(Offset::new(6.0, 8.0)), Offset::new(3.0, 4.0));
        assert_eq!(m.transform_point(Offset::new(10.0, 8.0)), Offset::new(5.0, 4.0));
        assert_eq!(global_rect(&t, leaf), Some(Rect::from_ltwh(0.0, 0.0, 20.0, 20.0)));
    }

    #[test]
    fn entries_pushed_from_outside_get_a_solved_translation() {
        let mut result = HitTestResult::default();
        result.entries.push(HitTestEntry {
            id: RenderId::default(),
            local_position: Offset::new(1.0, 2.0),
        });
        let m = hit_entry_transform(&result, 0, Offset::new(11.0, 12.0));
        assert_eq!(m.transform_point(Offset::new(11.0, 12.0)), Offset::new(1.0, 2.0));
    }
}
