//! Render-tree transforms the input layer needs: the global-to-local
//! transform of a hit test entry (Flutter's `HitTestEntry.transform`) and
//! the global rectangle of a render object (Flutter's
//! `RenderObject.getTransformTo` plus `MatrixUtils.transformRect`).
//!
//! `molt_render` has no generic "paint transform of a child" hook yet, so
//! the linear part (scale, rotation, skew) comes from the transforming
//! render objects this crate knows: [`RenderTransform`],
//! [`RenderRotatedBox`] and [`RenderFittedBox`]. Translations of any kind
//! (offsets, fractional translations, scroll offsets) are exact for hit
//! test entries, because the translation is solved from the entry's local
//! position.

use molt_core::{Affine, Offset, Rect};
use molt_render::{
    HitTestEntry, RenderFittedBox, RenderFractionalTranslation, RenderId, RenderRotatedBox, RenderTransform,
    RenderTree,
};

/// The transform `parent` applies to `child` when painting, before the
/// child's offset: `child -> parent = paint * translate(offset)`.
/// `for_hit` leaves out transforms that are not applied to hit tests.
fn child_paint_transform(tree: &RenderTree, parent: RenderId, for_hit: bool) -> Option<Affine> {
    if let Some(t) = tree.object::<RenderTransform>(parent) {
        if for_hit && !t.transform_hit_tests {
            return None;
        }
        let size = tree.size(parent)?;
        return Some(t.effective_transform(size));
    }
    if let Some(r) = tree.object::<RenderRotatedBox>(parent) {
        return r.paint_transform();
    }
    if let Some(f) = tree.object::<RenderFittedBox>(parent) {
        return f.paint_transform();
    }
    if let Some(f) = tree.object::<RenderFractionalTranslation>(parent) {
        if for_hit && !f.transform_hit_tests {
            return None;
        }
        let size = tree.size(parent)?;
        return Some(Affine::translate(Offset::new(
            f.translation.dx * size.width,
            f.translation.dy * size.height,
        )));
    }
    None
}

/// The transform from `id`'s local coordinates to the root's.
pub(crate) fn local_to_global(tree: &RenderTree, id: RenderId, for_hit: bool) -> Affine {
    let mut transform = Affine::IDENTITY;
    let mut current = id;
    while let Some(parent) = tree.parent(current) {
        let offset = tree.offset(current).unwrap_or(Offset::ZERO);
        let step = match child_paint_transform(tree, parent, for_hit) {
            Some(paint) => paint * Affine::translate(offset),
            None => Affine::translate(offset),
        };
        transform = step * transform;
        current = parent;
    }
    transform
}

/// `transform` without its translation.
fn linear(transform: Affine) -> Affine {
    let [a, b, c, d, _, _] = transform.coeffs();
    Affine::new([a, b, c, d, 0.0, 0.0])
}

/// The global-to-local transform of a hit test entry hit at `global`.
///
/// The linear part is the inverse of the known transforms above the entry;
/// the translation is solved so that `global` maps to the entry's recorded
/// local position exactly.
pub(crate) fn hit_entry_transform(tree: &RenderTree, entry: &HitTestEntry, global: Offset) -> Affine {
    let inverse = linear(local_to_global(tree, entry.id, true))
        .inverse()
        .unwrap_or(Affine::IDENTITY);
    let translation = entry.local_position - inverse.transform_point(global);
    Affine::translate(translation) * inverse
}

/// The bounding box of `id` in root coordinates, through paint transforms.
pub(crate) fn global_rect(tree: &RenderTree, id: RenderId) -> Option<Rect> {
    let size = tree.size(id)?;
    let local = Rect::from_origin_size(Offset::ZERO, size);
    Some(local_to_global(tree, id, false).transform_rect_bbox(local))
}

#[cfg(test)]
mod tests {
    use molt_core::{BoxConstraints, Size};
    use molt_render::RenderConstrainedBox;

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
        let entry = HitTestEntry {
            id: leaf,
            local_position: Offset::new(3.0, 4.0),
        };
        let m = hit_entry_transform(&t, &entry, Offset::new(6.0, 8.0));
        assert_eq!(m.transform_point(Offset::new(6.0, 8.0)), Offset::new(3.0, 4.0));
        assert_eq!(m.transform_point(Offset::new(10.0, 8.0)), Offset::new(5.0, 4.0));
        assert_eq!(
            global_rect(&t, leaf),
            Some(Rect::from_ltwh(0.0, 0.0, 20.0, 20.0))
        );
    }
}
