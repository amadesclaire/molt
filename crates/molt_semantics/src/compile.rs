//! Turns a [`SemanticsInput`] into the shape of the semantics tree.
//!
//! A port of Flutter's semantics compile step
//! (`RenderObject._getSemanticsForParent` with its `_SemanticsFragment`
//! classes and `_SemanticsGeometry`), restructured as passes over the flat
//! pre-order element list so that no pass recurses:
//!
//! 1. top-down: which elements are excluded, which merge into a parent,
//!    which have user actions blocked;
//! 2. bottom-up (reverse pre-order, so children come before parents): build
//!    fragments, decide which become explicit nodes, absorb the rest into
//!    their nearest annotated ancestor;
//! 3. from the root fragment: find the reachable explicit fragments, which
//!    are the nodes, and each node's child nodes;
//! 4. top-down: geometry (transform relative to the parent node, clipping,
//!    hidden and dropped nodes);
//! 5. from the root: the final node list, skipping dropped subtrees.

use molt_core::{Affine, Rect};

use crate::builder::{SemanticsInput, SourceKey};
use crate::config::SemanticsConfiguration;
use crate::flags::SemanticsFlag;
use crate::node::Handlers;
use crate::types::SemanticsTag;

/// One node of the compiled tree.
#[derive(Clone, Debug)]
pub(crate) struct CompiledNode {
    pub key: SourceKey,
    /// Indices into the compiled list, paint order.
    pub children: Vec<usize>,
    pub rect: Rect,
    pub transform: Affine,
    pub config: SemanticsConfiguration,
    pub handlers: Handlers,
    pub tags: Vec<SemanticsTag>,
    pub merged_into_parent: bool,
}

/// Flutter's `_SwitchableSemanticsFragment` (and the root fragment).
struct Fragment {
    explicit: bool,
    merge_into_parent: bool,
    config: SemanticsConfiguration,
    handlers: Handlers,
    /// Child fragments (element indices), paint order.
    children: Vec<usize>,
    tags: Vec<SemanticsTag>,
}

#[derive(Clone, Copy, Default)]
struct Geometry {
    rect: Rect,
    transform: Affine,
    hidden: bool,
    dropped: bool,
}

/// Clip state handed to an element's children.
#[derive(Clone, Copy)]
struct ClipState {
    /// Maps the element's coordinates to its frame (nearest node at or above).
    frame: Affine,
    semantics: Option<Rect>,
    paint: Option<Rect>,
}

fn intersect(a: Option<Rect>, b: Option<Rect>) -> Option<Rect> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.intersect(b)),
        (a, None) => a,
        (None, b) => b,
    }
}

/// Maps a rect from the parent frame into a node's coordinates, given the
/// node's transform to that frame. Flutter's `_transformRect`.
fn into_local(rect: Rect, transform: Affine) -> Rect {
    if rect.is_empty() {
        return Rect::ZERO;
    }
    transform
        .inverse()
        .map_or(Rect::ZERO, |inv| inv.transform_rect_bbox(rect))
}

/// Compiles `input`. The first node is the root; the list is in pre-order.
#[allow(clippy::too_many_lines)]
pub(crate) fn compile(input: &SemanticsInput) -> Vec<CompiledNode> {
    let elements = &input.elements;
    let n = elements.len();
    if n == 0 {
        return Vec::new();
    }

    // Pass 1: inherited state.
    let mut excluded = vec![false; n];
    let mut merge_in = vec![false; n];
    let mut block_in = vec![false; n];
    for i in 1..n {
        let Some(p) = input.parent(i) else { continue };
        let (Some(pe), true) = (elements.get(p), p < i) else {
            continue;
        };
        excluded[i] = excluded[p] || pe.exclude_descendants;
        merge_in[i] = merge_in[p] || pe.config.is_merging_semantics_of_descendants;
        block_in[i] = block_in[p] || pe.config.is_blocking_user_actions;
    }

    // Pass 2: fragments, bottom-up.
    let mut frags: Vec<Option<Fragment>> = (0..n).map(|_| None).collect();
    // Per element: (drops semantics of previous siblings, interesting fragments).
    let mut results: Vec<(bool, Vec<usize>)> = vec![(false, Vec::new()); n];
    for i in (0..n).rev() {
        if excluded[i] {
            continue;
        }
        let Some(el) = elements.get(i) else { continue };
        let mut cfg = el.config.clone();
        if block_in[i] {
            cfg.is_blocking_user_actions = true;
        }
        let is_root = i == 0;
        let forking = !is_root && !cfg.has_been_annotated() && !cfg.is_semantic_boundary;
        let explicit_children = cfg.explicit_child_nodes || is_root;
        let mut drop_previous = cfg.is_blocking_semantics_of_previously_painted_nodes;
        let mut fragments: Vec<usize> = Vec::new();
        let mut to_explicit: Vec<usize> = Vec::new();
        if !el.exclude_descendants {
            for &c in input.children(i) {
                let Some(slot) = results.get_mut(c) else { continue };
                let (drops, interesting) = std::mem::take(slot);
                if drops {
                    fragments.clear();
                    to_explicit.clear();
                    if !cfg.is_semantic_boundary {
                        drop_previous = true;
                    }
                }
                for f in interesting {
                    fragments.push(f);
                    let Some(frag) = frags.get_mut(f).and_then(Option::as_mut) else {
                        continue;
                    };
                    frag.tags.extend(cfg.tags_for_children.iter().cloned());
                    if explicit_children {
                        frag.explicit = true;
                        continue;
                    }
                    if frag.explicit || forking {
                        continue;
                    }
                    if !cfg.is_compatible_with(&frag.config) {
                        to_explicit.push(f);
                    }
                    let Some(frag) = frags.get(f).and_then(Option::as_ref) else {
                        continue;
                    };
                    for &s in &fragments[..fragments.len() - 1] {
                        let Some(sibling) = frags.get(s).and_then(Option::as_ref) else {
                            continue;
                        };
                        if !sibling.explicit && !frag.config.is_compatible_with(&sibling.config) {
                            to_explicit.push(f);
                            to_explicit.push(s);
                        }
                    }
                }
            }
        }
        for f in to_explicit {
            if let Some(frag) = frags.get_mut(f).and_then(Option::as_mut) {
                frag.explicit = true;
            }
        }
        if forking {
            results[i] = (drop_previous, fragments);
            continue;
        }
        let mut handlers = Handlers::own(&cfg, el.key);
        let explicit = is_root || cfg.is_semantic_boundary;
        let mut merged = cfg;
        for &f in &fragments {
            if let Some(child) = frags.get_mut(f).and_then(Option::as_mut)
                && !child.explicit
            {
                let child_config = std::mem::take(&mut child.config);
                merged.absorb(&child_config);
                handlers.absorb(std::mem::take(&mut child.handlers));
            }
        }
        frags[i] = Some(Fragment {
            explicit,
            merge_into_parent: merge_in[i],
            config: merged,
            handlers,
            children: fragments,
            tags: Vec::new(),
        });
        results[i] = (drop_previous, vec![i]);
    }

    // Pass 3: reachable nodes and their child nodes.
    let mut is_node = vec![false; n];
    let mut node_children: Vec<Vec<usize>> = vec![Vec::new(); n];
    is_node[0] = true;
    let mut todo = vec![0usize];
    while let Some(e) = todo.pop() {
        let mut kids = Vec::new();
        let mut stack: Vec<usize> = frags
            .get(e)
            .and_then(Option::as_ref)
            .map(|f| f.children.iter().rev().copied().collect())
            .unwrap_or_default();
        while let Some(f) = stack.pop() {
            let Some(frag) = frags.get(f).and_then(Option::as_ref) else {
                continue;
            };
            if frag.explicit {
                kids.push(f);
            } else {
                stack.extend(frag.children.iter().rev().copied());
            }
        }
        for &k in &kids {
            if !is_node[k] {
                is_node[k] = true;
                todo.push(k);
            }
        }
        node_children[e] = kids;
    }

    // Pass 4: geometry.
    let mut geometry = vec![Geometry::default(); n];
    let mut clips = vec![
        ClipState {
            frame: Affine::IDENTITY,
            semantics: None,
            paint: None,
        };
        n
    ];
    for i in 0..n {
        if excluded[i] {
            continue;
        }
        let Some(el) = elements.get(i) else { continue };
        let (to_frame, sem_in, paint_in) = match input.parent(i).and_then(|p| clips.get(p)) {
            Some(state) => (state.frame * el.transform, state.semantics, state.paint),
            None => (el.transform, None, None),
        };
        let mut state = if is_node[i] {
            let sem = sem_in.map(|r| into_local(r, to_frame));
            let paint = paint_in.map(|r| into_local(r, to_frame));
            let mut rect = sem.map_or(el.rect, |s| s.intersect(el.rect));
            let mut hidden = false;
            if let Some(pc) = paint {
                let painted = pc.intersect(rect);
                hidden = painted.is_empty() && !rect.is_empty();
                if !hidden {
                    rect = painted;
                }
            }
            geometry[i] = Geometry {
                rect,
                transform: to_frame,
                hidden: hidden && !merge_in[i],
                dropped: i != 0 && !merge_in[i] && rect.is_empty(),
            };
            ClipState {
                frame: Affine::IDENTITY,
                semantics: sem,
                paint,
            }
        } else {
            ClipState {
                frame: to_frame,
                semantics: sem_in,
                paint: paint_in,
            }
        };
        let to_frame_rect = |r: Rect| state.frame.transform_rect_bbox(r);
        if let Some(sc) = el.semantics_clip {
            state.semantics = Some(to_frame_rect(sc));
            state.paint = intersect(state.paint, el.paint_clip.map(to_frame_rect));
        } else if let Some(pc) = el.paint_clip {
            let pc = to_frame_rect(pc);
            state.semantics = intersect(state.semantics, Some(pc));
            state.paint = intersect(state.paint, Some(pc));
        }
        clips[i] = state;
    }

    // Pass 5: the node list.
    let mut out: Vec<CompiledNode> = Vec::new();
    let mut stack: Vec<(usize, Option<usize>)> = vec![(0, None)];
    while let Some((e, parent)) = stack.pop() {
        let (Some(el), Some(frag)) = (elements.get(e), frags.get_mut(e).and_then(Option::as_mut)) else {
            continue;
        };
        let geo = geometry[e];
        let mut config = std::mem::take(&mut frag.config);
        if geo.hidden {
            config.flags.insert(SemanticsFlag::IsHidden);
        }
        let mut tags = std::mem::take(&mut frag.tags);
        tags.sort();
        tags.dedup();
        let index = out.len();
        out.push(CompiledNode {
            key: el.key,
            children: Vec::new(),
            rect: geo.rect,
            transform: geo.transform,
            config,
            handlers: std::mem::take(&mut frag.handlers),
            tags,
            merged_into_parent: frag.merge_into_parent,
        });
        if let Some(p) = parent
            && let Some(parent_node) = out.get_mut(p)
        {
            parent_node.children.push(index);
        }
        for &k in node_children[e].iter().rev() {
            if !geometry[k].dropped {
                stack.push((k, Some(index)));
            }
        }
    }
    fill_scroll_indices(&mut out);
    out
}

/// Flutter's `_RenderScrollSemantics.assembleSemanticsNode` rule: a
/// scrollable that has no `scroll_index` gets the `index_in_parent` of its
/// first child node (in paint order) that has one and is not hidden.
fn fill_scroll_indices(nodes: &mut [CompiledNode]) {
    for i in 0..nodes.len() {
        let Some(node) = nodes.get(i) else { continue };
        if node.config.scroll_index.is_some() || !node.config.is_scroll_container() {
            continue;
        }
        let first_visible = node.children.iter().find_map(|&c| {
            let child = nodes.get(c)?;
            if child.config.flags.contains(SemanticsFlag::IsHidden) {
                return None;
            }
            child.config.index_in_parent
        });
        if let Some(node) = nodes.get_mut(i) {
            node.config.scroll_index = first_visible;
        }
    }
}
