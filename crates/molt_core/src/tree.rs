//! An arena-backed tree with typed keys.
//!
//! Nodes live in a [`SlotMap`]. Parent, child and sibling links are
//! `Option<K>` keys, never pointers or reference-counted cells. A stale key
//! is detected by the slot map's generation check and reported as
//! [`TreeError::MissingNode`], so a dangling link cannot be followed.
//!
//! Children form an intrusive doubly linked list, which gives O(1) insertion
//! and removal at any position and keeps child order stable.
//!
//! A [`Tree`] is really a forest. Any number of nodes may be detached (have
//! no parent), and each of those is the root of its own subtree.

use std::fmt;

use slotmap::{Key, SlotMap};

/// Why a tree operation was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeError {
    /// A key does not refer to a live node.
    MissingNode,
    /// The node already has a parent. Detach it first, or use [`Tree::reparent`].
    AlreadyAttached,
    /// The operation would make a node its own ancestor.
    WouldCycle,
    /// The reference sibling is not a child of the given parent.
    NotAChild,
    /// The node still has children. Use [`Tree::remove_subtree`] to remove them too.
    HasChildren,
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingNode => "key does not refer to a live node",
            Self::AlreadyAttached => "node already has a parent",
            Self::WouldCycle => "operation would make a node its own ancestor",
            Self::NotAChild => "reference sibling is not a child of the given parent",
            Self::HasChildren => "node still has children",
        })
    }
}

impl std::error::Error for TreeError {}

#[derive(Debug)]
struct Links<K> {
    parent: Option<K>,
    first_child: Option<K>,
    last_child: Option<K>,
    prev_sibling: Option<K>,
    next_sibling: Option<K>,
    child_count: usize,
}

impl<K> Links<K> {
    const fn detached() -> Self {
        Self {
            parent: None,
            first_child: None,
            last_child: None,
            prev_sibling: None,
            next_sibling: None,
            child_count: 0,
        }
    }
}

#[derive(Debug)]
struct Entry<K, T> {
    links: Links<K>,
    value: T,
}

/// An arena of nodes linked into trees by typed keys.
#[derive(Debug)]
pub struct Tree<K: Key, T> {
    nodes: SlotMap<K, Entry<K, T>>,
}

impl<K: Key, T> Default for Tree<K, T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Key, T> Tree<K, T> {
    /// Creates an empty tree.
    pub fn new() -> Self {
        Self {
            nodes: SlotMap::with_key(),
        }
    }

    /// Number of live nodes, attached or not.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the arena holds no nodes.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Adds a detached node and returns its key.
    pub fn insert(&mut self, value: T) -> K {
        self.nodes.insert(Entry {
            links: Links::detached(),
            value,
        })
    }

    /// Whether `key` refers to a live node.
    pub fn contains(&self, key: K) -> bool {
        self.nodes.contains_key(key)
    }

    /// The value stored at `key`.
    pub fn get(&self, key: K) -> Option<&T> {
        self.nodes.get(key).map(|e| &e.value)
    }

    /// The value stored at `key`, mutably.
    pub fn get_mut(&mut self, key: K) -> Option<&mut T> {
        self.nodes.get_mut(key).map(|e| &mut e.value)
    }

    /// The parent of `key`, if it is attached.
    pub fn parent(&self, key: K) -> Option<K> {
        self.nodes.get(key)?.links.parent
    }

    /// The first child of `key`.
    pub fn first_child(&self, key: K) -> Option<K> {
        self.nodes.get(key)?.links.first_child
    }

    /// The last child of `key`.
    pub fn last_child(&self, key: K) -> Option<K> {
        self.nodes.get(key)?.links.last_child
    }

    /// The sibling after `key`.
    pub fn next_sibling(&self, key: K) -> Option<K> {
        self.nodes.get(key)?.links.next_sibling
    }

    /// The sibling before `key`.
    pub fn prev_sibling(&self, key: K) -> Option<K> {
        self.nodes.get(key)?.links.prev_sibling
    }

    /// How many children `key` has. Zero for a missing node.
    pub fn child_count(&self, key: K) -> usize {
        self.nodes.get(key).map_or(0, |e| e.links.child_count)
    }

    /// The children of `key` in order.
    pub fn children(&self, key: K) -> Children<'_, K, T> {
        Children {
            tree: self,
            next: self.first_child(key),
            next_back: self.last_child(key),
            remaining: self.child_count(key),
        }
    }

    /// The ancestors of `key`, nearest first. Does not include `key` itself.
    pub fn ancestors(&self, key: K) -> Ancestors<'_, K, T> {
        Ancestors {
            tree: self,
            next: self.parent(key),
        }
    }

    /// `key` and everything below it, in depth-first pre-order.
    pub fn descendants(&self, key: K) -> Descendants<'_, K, T> {
        Descendants {
            tree: self,
            root: key,
            next: self.contains(key).then_some(key),
        }
    }

    /// The topmost ancestor of `key`, which is `key` itself when it is detached.
    pub fn root_of(&self, key: K) -> Option<K> {
        if !self.contains(key) {
            return None;
        }
        Some(self.ancestors(key).last().unwrap_or(key))
    }

    /// Number of ancestors above `key`. Zero for a detached or missing node.
    pub fn depth(&self, key: K) -> usize {
        self.ancestors(key).count()
    }

    /// Whether `ancestor` is `key` or one of its ancestors.
    pub fn is_ancestor_or_self(&self, ancestor: K, key: K) -> bool {
        ancestor == key || self.ancestors(key).any(|a| a == ancestor)
    }

    /// Attaches the detached node `child` as the last child of `parent`.
    ///
    /// # Errors
    ///
    /// - [`TreeError::MissingNode`] if either key is stale.
    /// - [`TreeError::AlreadyAttached`] if `child` has a parent.
    /// - [`TreeError::WouldCycle`] if `child` is `parent` or one of its ancestors.
    pub fn append_child(&mut self, parent: K, child: K) -> Result<(), TreeError> {
        let after = self.last_child(parent);
        self.insert_child_after(parent, child, after)
    }

    /// Attaches the detached node `child` to `parent`, right after the sibling
    /// `after`. Passing `None` makes it the first child.
    ///
    /// # Errors
    ///
    /// Same as [`append_child`](Self::append_child), plus
    /// [`TreeError::NotAChild`] if `after` is not a child of `parent`.
    pub fn insert_child_after(&mut self, parent: K, child: K, after: Option<K>) -> Result<(), TreeError> {
        // Validate everything before touching any link, so a refused call
        // leaves the tree exactly as it was.
        if !self.contains(parent) {
            return Err(TreeError::MissingNode);
        }
        let child_links = &self.nodes.get(child).ok_or(TreeError::MissingNode)?.links;
        if child_links.parent.is_some() {
            return Err(TreeError::AlreadyAttached);
        }
        if self.is_ancestor_or_self(child, parent) {
            return Err(TreeError::WouldCycle);
        }
        if let Some(after) = after
            && (after == child || self.parent(after) != Some(parent))
        {
            return Err(TreeError::NotAChild);
        }

        let next = match after {
            Some(after) => self.next_sibling(after),
            None => self.first_child(parent),
        };

        if let Some(entry) = self.nodes.get_mut(child) {
            entry.links.parent = Some(parent);
            entry.links.prev_sibling = after;
            entry.links.next_sibling = next;
        }
        if let Some(entry) = after.and_then(|k| self.nodes.get_mut(k)) {
            entry.links.next_sibling = Some(child);
        }
        if let Some(entry) = next.and_then(|k| self.nodes.get_mut(k)) {
            entry.links.prev_sibling = Some(child);
        }
        if let Some(entry) = self.nodes.get_mut(parent) {
            if after.is_none() {
                entry.links.first_child = Some(child);
            }
            if next.is_none() {
                entry.links.last_child = Some(child);
            }
            entry.links.child_count += 1;
        }
        Ok(())
    }

    /// Detaches `child` from its parent, keeping its own subtree intact.
    ///
    /// Detaching a node that has no parent does nothing. Returns the former
    /// parent.
    ///
    /// # Errors
    ///
    /// [`TreeError::MissingNode`] if `child` is stale.
    pub fn detach(&mut self, child: K) -> Result<Option<K>, TreeError> {
        let entry = self.nodes.get_mut(child).ok_or(TreeError::MissingNode)?;
        let Some(parent) = entry.links.parent.take() else {
            return Ok(None);
        };
        let prev = entry.links.prev_sibling.take();
        let next = entry.links.next_sibling.take();

        if let Some(entry) = prev.and_then(|k| self.nodes.get_mut(k)) {
            entry.links.next_sibling = next;
        }
        if let Some(entry) = next.and_then(|k| self.nodes.get_mut(k)) {
            entry.links.prev_sibling = prev;
        }
        if let Some(entry) = self.nodes.get_mut(parent) {
            if prev.is_none() {
                entry.links.first_child = next;
            }
            if next.is_none() {
                entry.links.last_child = prev;
            }
            entry.links.child_count -= 1;
        }
        Ok(Some(parent))
    }

    /// Moves `child`, with its subtree, to the end of `new_parent`'s children.
    ///
    /// The node may be attached or detached beforehand. A refused call leaves
    /// the tree unchanged.
    ///
    /// # Errors
    ///
    /// - [`TreeError::MissingNode`] if either key is stale.
    /// - [`TreeError::WouldCycle`] if `child` is `new_parent` or one of its ancestors.
    pub fn reparent(&mut self, child: K, new_parent: K) -> Result<(), TreeError> {
        if !self.contains(child) || !self.contains(new_parent) {
            return Err(TreeError::MissingNode);
        }
        if self.is_ancestor_or_self(child, new_parent) {
            return Err(TreeError::WouldCycle);
        }
        self.detach(child)?;
        self.append_child(new_parent, child)
    }

    /// Moves `child` to sit right after its sibling `after`, or first when
    /// `after` is `None`. The parent does not change.
    ///
    /// # Errors
    ///
    /// - [`TreeError::MissingNode`] if `child` is stale.
    /// - [`TreeError::NotAChild`] if `child` is detached, or `after` is not
    ///   another child of the same parent.
    pub fn move_child_after(&mut self, child: K, after: Option<K>) -> Result<(), TreeError> {
        if !self.contains(child) {
            return Err(TreeError::MissingNode);
        }
        let parent = self.parent(child).ok_or(TreeError::NotAChild)?;
        if let Some(after) = after
            && (after == child || self.parent(after) != Some(parent))
        {
            return Err(TreeError::NotAChild);
        }
        if self.prev_sibling(child) == after {
            return Ok(());
        }
        self.detach(child)?;
        self.insert_child_after(parent, child, after)
    }

    /// Removes a childless node from the arena and returns its value. The
    /// node is detached from its parent first.
    ///
    /// # Errors
    ///
    /// - [`TreeError::MissingNode`] if `key` is stale.
    /// - [`TreeError::HasChildren`] if the node has children.
    pub fn remove(&mut self, key: K) -> Result<T, TreeError> {
        let entry = self.nodes.get(key).ok_or(TreeError::MissingNode)?;
        if entry.links.first_child.is_some() {
            return Err(TreeError::HasChildren);
        }
        self.detach(key)?;
        self.nodes
            .remove(key)
            .map(|e| e.value)
            .ok_or(TreeError::MissingNode)
    }

    /// Removes `key` and everything below it from the arena.
    ///
    /// Returns the removed keys and values in depth-first pre-order. No node
    /// of the subtree is left behind, so nothing is orphaned.
    ///
    /// # Errors
    ///
    /// [`TreeError::MissingNode`] if `key` is stale.
    pub fn remove_subtree(&mut self, key: K) -> Result<Vec<(K, T)>, TreeError> {
        self.detach(key)?;
        let keys: Vec<K> = self.descendants(key).collect();
        let mut removed = Vec::with_capacity(keys.len());
        for k in keys {
            if let Some(entry) = self.nodes.remove(k) {
                removed.push((k, entry.value));
            }
        }
        Ok(removed)
    }

    /// Every live key with its value, in arena order.
    pub fn iter(&self) -> impl Iterator<Item = (K, &T)> {
        self.nodes.iter().map(|(k, e)| (k, &e.value))
    }

    /// Every live node that has no parent.
    pub fn roots(&self) -> impl Iterator<Item = K> + '_ {
        self.nodes
            .iter()
            .filter(|(_, e)| e.links.parent.is_none())
            .map(|(k, _)| k)
    }
}

/// Iterator over the children of a node. See [`Tree::children`].
#[derive(Debug)]
pub struct Children<'a, K: Key, T> {
    tree: &'a Tree<K, T>,
    next: Option<K>,
    next_back: Option<K>,
    remaining: usize,
}

impl<K: Key, T> Iterator for Children<'_, K, T> {
    type Item = K;

    fn next(&mut self) -> Option<K> {
        if self.remaining == 0 {
            return None;
        }
        let current = self.next?;
        self.remaining -= 1;
        self.next = self.tree.next_sibling(current);
        Some(current)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl<K: Key, T> DoubleEndedIterator for Children<'_, K, T> {
    fn next_back(&mut self) -> Option<K> {
        if self.remaining == 0 {
            return None;
        }
        let current = self.next_back?;
        self.remaining -= 1;
        self.next_back = self.tree.prev_sibling(current);
        Some(current)
    }
}

impl<K: Key, T> ExactSizeIterator for Children<'_, K, T> {}

/// Iterator over the ancestors of a node. See [`Tree::ancestors`].
#[derive(Debug)]
pub struct Ancestors<'a, K: Key, T> {
    tree: &'a Tree<K, T>,
    next: Option<K>,
}

impl<K: Key, T> Iterator for Ancestors<'_, K, T> {
    type Item = K;

    fn next(&mut self) -> Option<K> {
        let current = self.next?;
        self.next = self.tree.parent(current);
        Some(current)
    }
}

/// Pre-order iterator over a subtree. See [`Tree::descendants`].
///
/// The walk follows the links directly and keeps no stack, so it uses
/// constant memory however deep the tree is.
#[derive(Debug)]
pub struct Descendants<'a, K: Key, T> {
    tree: &'a Tree<K, T>,
    root: K,
    next: Option<K>,
}

impl<K: Key, T> Iterator for Descendants<'_, K, T> {
    type Item = K;

    fn next(&mut self) -> Option<K> {
        let current = self.next?;
        self.next = self.tree.first_child(current).or_else(|| {
            // No children: climb until a node has a next sibling, stopping at the root.
            let mut node = current;
            loop {
                if node == self.root {
                    return None;
                }
                if let Some(sibling) = self.tree.next_sibling(node) {
                    return Some(sibling);
                }
                node = self.tree.parent(node)?;
            }
        });
        Some(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    slotmap::new_key_type! { struct Id; }

    fn kids(tree: &Tree<Id, &'static str>, key: Id) -> Vec<&'static str> {
        tree.children(key).filter_map(|k| tree.get(k).copied()).collect()
    }

    /// Checks every link invariant across the whole arena.
    fn assert_consistent(tree: &Tree<Id, &'static str>) {
        for (key, _) in tree.iter() {
            let forward: Vec<Id> = tree.children(key).collect();
            let mut backward: Vec<Id> = tree.children(key).rev().collect();
            backward.reverse();
            assert_eq!(forward, backward, "forward and backward child lists disagree");
            assert_eq!(forward.len(), tree.child_count(key));
            assert_eq!(tree.first_child(key), forward.first().copied());
            assert_eq!(tree.last_child(key), forward.last().copied());
            for (i, child) in forward.iter().enumerate() {
                assert_eq!(tree.parent(*child), Some(key));
                assert_eq!(tree.prev_sibling(*child), i.checked_sub(1).map(|j| forward[j]));
                assert_eq!(tree.next_sibling(*child), forward.get(i + 1).copied());
            }
            if tree.parent(key).is_none() {
                assert_eq!(tree.prev_sibling(key), None);
                assert_eq!(tree.next_sibling(key), None);
            }
        }
    }

    #[test]
    fn append_keeps_order() {
        let mut t = Tree::<Id, _>::new();
        let root = t.insert("root");
        let a = t.insert("a");
        let b = t.insert("b");
        let c = t.insert("c");
        t.append_child(root, a).unwrap();
        t.append_child(root, b).unwrap();
        t.append_child(root, c).unwrap();
        assert_eq!(kids(&t, root), ["a", "b", "c"]);
        assert_eq!(t.child_count(root), 3);
        assert_eq!(t.parent(b), Some(root));
        assert_eq!(t.depth(b), 1);
        assert_consistent(&t);
    }

    #[test]
    fn insert_after_positions() {
        let mut t = Tree::<Id, _>::new();
        let root = t.insert("root");
        let a = t.insert("a");
        let b = t.insert("b");
        let c = t.insert("c");
        let d = t.insert("d");
        t.append_child(root, a).unwrap();
        t.append_child(root, c).unwrap();
        t.insert_child_after(root, b, Some(a)).unwrap();
        t.insert_child_after(root, d, None).unwrap();
        assert_eq!(kids(&t, root), ["d", "a", "b", "c"]);
        assert_consistent(&t);
    }

    #[test]
    fn attach_refuses_second_parent() {
        let mut t = Tree::<Id, _>::new();
        let p1 = t.insert("p1");
        let p2 = t.insert("p2");
        let c = t.insert("c");
        t.append_child(p1, c).unwrap();
        assert_eq!(t.append_child(p2, c), Err(TreeError::AlreadyAttached));
        assert_eq!(t.parent(c), Some(p1));
        assert_consistent(&t);
    }

    #[test]
    fn cycles_are_refused() {
        let mut t = Tree::<Id, _>::new();
        let a = t.insert("a");
        let b = t.insert("b");
        let c = t.insert("c");
        t.append_child(a, b).unwrap();
        t.append_child(b, c).unwrap();
        assert_eq!(t.append_child(a, a), Err(TreeError::WouldCycle));
        assert_eq!(t.append_child(c, a), Err(TreeError::WouldCycle));
        assert_eq!(t.reparent(a, c), Err(TreeError::WouldCycle));
        assert_eq!(t.reparent(b, b), Err(TreeError::WouldCycle));
        // A refused reparent must not have detached anything.
        assert_eq!(t.parent(b), Some(a));
        assert_eq!(t.parent(c), Some(b));
        assert_consistent(&t);
    }

    #[test]
    fn detach_keeps_subtree_and_reattaches() {
        let mut t = Tree::<Id, _>::new();
        let root = t.insert("root");
        let a = t.insert("a");
        let b = t.insert("b");
        let a1 = t.insert("a1");
        let a2 = t.insert("a2");
        t.append_child(root, a).unwrap();
        t.append_child(root, b).unwrap();
        t.append_child(a, a1).unwrap();
        t.append_child(a, a2).unwrap();

        assert_eq!(t.detach(a), Ok(Some(root)));
        assert_eq!(kids(&t, root), ["b"]);
        assert_eq!(t.parent(a), None);
        assert_eq!(kids(&t, a), ["a1", "a2"]);
        assert_eq!(t.root_of(a2), Some(a));
        assert_eq!(t.len(), 5);
        assert_consistent(&t);

        // Detaching again is a no-op.
        assert_eq!(t.detach(a), Ok(None));

        t.append_child(b, a).unwrap();
        assert_eq!(t.root_of(a2), Some(root));
        assert_eq!(t.depth(a2), 3);
        assert_consistent(&t);
    }

    #[test]
    fn reparent_moves_subtree() {
        let mut t = Tree::<Id, _>::new();
        let root = t.insert("root");
        let a = t.insert("a");
        let b = t.insert("b");
        let a1 = t.insert("a1");
        t.append_child(root, a).unwrap();
        t.append_child(root, b).unwrap();
        t.append_child(a, a1).unwrap();
        t.reparent(a1, b).unwrap();
        assert!(kids(&t, a).is_empty());
        assert_eq!(kids(&t, b), ["a1"]);
        assert_consistent(&t);
    }

    #[test]
    fn move_child_reorders() {
        let mut t = Tree::<Id, _>::new();
        let root = t.insert("root");
        let a = t.insert("a");
        let b = t.insert("b");
        let c = t.insert("c");
        for k in [a, b, c] {
            t.append_child(root, k).unwrap();
        }
        t.move_child_after(a, Some(c)).unwrap();
        assert_eq!(kids(&t, root), ["b", "c", "a"]);
        t.move_child_after(c, None).unwrap();
        assert_eq!(kids(&t, root), ["c", "b", "a"]);
        assert_eq!(t.move_child_after(a, Some(a)), Err(TreeError::NotAChild));
        assert_consistent(&t);
    }

    #[test]
    fn descendants_pre_order() {
        let mut t = Tree::<Id, _>::new();
        let root = t.insert("root");
        let a = t.insert("a");
        let b = t.insert("b");
        let a1 = t.insert("a1");
        let a2 = t.insert("a2");
        let b1 = t.insert("b1");
        t.append_child(root, a).unwrap();
        t.append_child(root, b).unwrap();
        t.append_child(a, a1).unwrap();
        t.append_child(a, a2).unwrap();
        t.append_child(b, b1).unwrap();
        let order: Vec<_> = t.descendants(root).filter_map(|k| t.get(k).copied()).collect();
        assert_eq!(order, ["root", "a", "a1", "a2", "b", "b1"]);
        // A subtree walk must not escape into the siblings of its root.
        let sub: Vec<_> = t.descendants(a).filter_map(|k| t.get(k).copied()).collect();
        assert_eq!(sub, ["a", "a1", "a2"]);
    }

    #[test]
    fn remove_subtree_leaves_no_orphans() {
        let mut t = Tree::<Id, _>::new();
        let root = t.insert("root");
        let a = t.insert("a");
        let a1 = t.insert("a1");
        let a11 = t.insert("a11");
        let b = t.insert("b");
        t.append_child(root, a).unwrap();
        t.append_child(a, a1).unwrap();
        t.append_child(a1, a11).unwrap();
        t.append_child(root, b).unwrap();

        let removed = t.remove_subtree(a).unwrap();
        assert_eq!(removed.len(), 3);
        assert_eq!(t.len(), 2);
        assert!(!t.contains(a) && !t.contains(a1) && !t.contains(a11));
        assert_eq!(kids(&t, root), ["b"]);
        assert_eq!(t.roots().collect::<Vec<_>>(), [root]);
        assert_consistent(&t);
    }

    #[test]
    fn remove_refuses_node_with_children() {
        let mut t = Tree::<Id, _>::new();
        let a = t.insert("a");
        let b = t.insert("b");
        t.append_child(a, b).unwrap();
        assert_eq!(t.remove(a), Err(TreeError::HasChildren));
        assert_eq!(t.remove(b), Ok("b"));
        assert_eq!(t.remove(a), Ok("a"));
        assert!(t.is_empty());
    }

    #[test]
    fn stale_keys_are_reported() {
        let mut t = Tree::<Id, _>::new();
        let a = t.insert("a");
        let b = t.insert("b");
        t.remove(b).unwrap();
        assert_eq!(t.append_child(a, b), Err(TreeError::MissingNode));
        assert_eq!(t.append_child(b, a), Err(TreeError::MissingNode));
        assert_eq!(t.detach(b), Err(TreeError::MissingNode));
        // A reused slot gets a new generation, so the old key stays dead.
        let c = t.insert("c");
        assert!(!t.contains(b));
        assert!(t.contains(c));
    }

    #[test]
    fn deep_tree_walks_without_recursion() {
        let mut t = Tree::<Id, _>::new();
        let root = t.insert("n");
        let mut tip = root;
        for _ in 0..5_000 {
            let next = t.insert("n");
            t.append_child(tip, next).unwrap();
            tip = next;
        }
        assert_eq!(t.descendants(root).count(), 5_001);
        assert_eq!(t.depth(tip), 5_000);
        assert_eq!(t.remove_subtree(root).unwrap().len(), 5_001);
    }
}
