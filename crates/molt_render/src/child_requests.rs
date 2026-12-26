//! [`SliverChildRequests`] and [`ChildRequest`]: the outbox through which
//! lazy slivers ask the widget layer for children.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use crate::tree::RenderId;

/// What one lazy sliver wants changed about its children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildRequest {
    /// The first index the sliver needs, inclusive.
    pub first_needed: usize,
    /// The last index the sliver needs, inclusive, covering the cache area.
    /// When `last_needed < first_needed` the sliver needs no children.
    pub last_needed: usize,
    /// Children the sliver no longer needs, which the widget layer should
    /// remove (or keep alive elsewhere). Includes children outside the
    /// needed range, children without [`SliverMultiBoxParentData`](crate::SliverMultiBoxParentData),
    /// and children whose index repeats or breaks the increasing order.
    pub remove: Vec<RenderId>,
    /// Whether the sliver reached the end of its list (its last index, per
    /// its `child_count`) while laying out, like Flutter's
    /// `setDidUnderflow`. Informational.
    pub underflow: bool,
}

impl ChildRequest {
    /// The needed indices, or `None` when no child is needed.
    pub fn needed(&self) -> Option<RangeInclusive<usize>> {
        (self.first_needed <= self.last_needed).then_some(self.first_needed..=self.last_needed)
    }
}

/// The outbox of [`ChildRequest`]s, one per sliver, stored as a service on
/// the [`RenderTree`](crate::RenderTree), through which lazy slivers ask the
/// widget layer for children, since layout cannot call into it.
///
/// Flutter's `RenderSliverList` calls back into its child manager in the
/// middle of `performLayout` to build or drop children. molt layout cannot
/// re-enter the widget layer, so a lazy sliver lays out the children it
/// has, and when it needs others it records a [`ChildRequest`] here. The
/// widget layer drains the service after
/// [`flush_layout`](crate::RenderTree::flush_layout), builds or removes
/// children, and flushes layout again until no requests remain:
///
/// ```text
/// tree.insert_service(SliverChildRequests::new());
/// loop {
///     tree.flush_layout()?;
///     let requests = tree.service_mut::<SliverChildRequests>().map(|r| r.drain()).unwrap_or_default();
///     if requests.is_empty() { break; }
///     for (sliver, request) in requests {
///         // remove request.remove, then build every index in request.needed()
///         // that the sliver does not have yet, as children in index order,
///         // each with SliverMultiBoxParentData::new(index).
///     }
/// }
/// ```
///
/// A sliver records nothing when it already holds exactly the children it
/// needs, so the loop ends. Without the service, slivers lay out what they
/// have and record nothing.
///
/// A sliver overwrites its request on every layout, and clears it when it
/// needs nothing, so after a flush the map holds exactly the slivers that
/// still want a change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SliverChildRequests {
    requests: BTreeMap<RenderId, ChildRequest>,
}

impl SliverChildRequests {
    /// An empty outbox.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `request` for `sliver`, replacing any earlier one.
    pub fn insert(&mut self, sliver: RenderId, request: ChildRequest) {
        self.requests.insert(sliver, request);
    }

    /// Removes and returns the request of `sliver`.
    pub fn remove(&mut self, sliver: RenderId) -> Option<ChildRequest> {
        self.requests.remove(&sliver)
    }

    /// The request of `sliver`, if any.
    pub fn get(&self, sliver: RenderId) -> Option<&ChildRequest> {
        self.requests.get(&sliver)
    }

    /// Whether no sliver has a pending request.
    pub fn is_empty(&self) -> bool {
        self.requests.is_empty()
    }

    /// How many slivers have a pending request.
    pub fn len(&self) -> usize {
        self.requests.len()
    }

    /// The pending requests, ordered by sliver id.
    pub fn iter(&self) -> impl Iterator<Item = (RenderId, &ChildRequest)> + '_ {
        self.requests.iter().map(|(id, r)| (*id, r))
    }

    /// Takes every pending request, ordered by sliver id.
    pub fn drain(&mut self) -> Vec<(RenderId, ChildRequest)> {
        std::mem::take(&mut self.requests).into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RenderTree;
    use crate::test_support::{Fixed, counter};
    use molt_core::Size;

    #[test]
    fn outbox_basics() {
        let mut t = RenderTree::new();
        let a = t.insert(Fixed::new(Size::ZERO, counter()));
        let b = t.insert(Fixed::new(Size::ZERO, counter()));
        let mut r = SliverChildRequests::new();
        assert!(r.is_empty());
        let req = ChildRequest {
            first_needed: 3,
            last_needed: 5,
            remove: vec![a],
            underflow: false,
        };
        assert_eq!(req.needed(), Some(3..=5));
        r.insert(b, req.clone());
        r.insert(
            a,
            ChildRequest {
                first_needed: 1,
                last_needed: 0,
                remove: Vec::new(),
                underflow: true,
            },
        );
        assert_eq!(r.len(), 2);
        assert_eq!(r.get(b), Some(&req));
        assert_eq!(r.get(a).and_then(ChildRequest::needed), None);
        assert_eq!(r.iter().count(), 2);
        assert_eq!(r.remove(a).map(|q| q.underflow), Some(true));
        let drained = r.drain();
        assert_eq!(drained, vec![(b, req)]);
        assert!(r.is_empty());
    }
}
