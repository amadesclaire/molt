//! The input the render layer hands to [`SemanticsOwner::update`](crate::SemanticsOwner::update).

use std::fmt;

use molt_core::{Affine, Offset, Rect};

use crate::config::SemanticsConfiguration;

/// Identifies the source object (render object) an element came from.
///
/// Any `u64` that is unique among the elements of one build and stable from
/// frame to frame. A `slotmap` key converts with `key.data().as_ffi()`.
/// Nodes are reused by this key, which is what keeps platform ids stable.
pub type SourceKey = u64;

/// One source object's contribution to a build.
///
/// Coordinates follow Flutter's render objects:
///
/// - `rect` is the semantic bounds in the element's own coordinates,
///   usually `Rect::from_origin_size(Offset::ZERO, size)`
///   (Flutter's `semanticBounds`);
/// - `transform` maps the element's coordinates into its parent element's
///   coordinates (Flutter's `applyPaintTransform`). For a box child at
///   `offset` that is `Affine::translate(offset)`. For the root element it
///   maps into the platform's coordinates, for example a device pixel ratio
///   scale;
/// - `paint_clip` and `semantics_clip` are in the element's own coordinates
///   and apply to its descendants, not to itself (Flutter's
///   `describeApproximatePaintClip` and `describeSemanticsClip`). A
///   descendant entirely outside the paint clip is marked hidden if it is
///   still inside the semantics clip, and dropped if it is outside both.
///   Without a semantics clip, the paint clip is used for both. A
///   semantics clip replaces the inherited one (a scrollable's cache
///   extent reaches past outer clips), as in Flutter.
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticsElement {
    /// Which source object this is.
    pub key: SourceKey,
    /// Semantic bounds in local coordinates.
    pub rect: Rect,
    /// Local to parent coordinates.
    pub transform: Affine,
    /// Approximate paint clip for descendants, local coordinates.
    pub paint_clip: Option<Rect>,
    /// Semantics clip for descendants, local coordinates.
    pub semantics_clip: Option<Rect>,
    /// What this object says about itself.
    pub config: SemanticsConfiguration,
    /// Ignore all descendants (Flutter's `ExcludeSemantics`, or a render
    /// object whose `visitChildrenForSemantics` skips children, such as
    /// `Offstage`). Children pushed below it are accepted and discarded.
    pub exclude_descendants: bool,
}

impl SemanticsElement {
    /// An element with bounds `rect`, identity transform and no semantics.
    pub fn new(key: SourceKey, rect: Rect) -> Self {
        Self {
            key,
            rect,
            transform: Affine::IDENTITY,
            paint_clip: None,
            semantics_clip: None,
            config: SemanticsConfiguration::default(),
            exclude_descendants: false,
        }
    }

    /// Sets the configuration.
    pub fn with_config(mut self, config: SemanticsConfiguration) -> Self {
        self.config = config;
        self
    }

    /// Sets the transform to the parent.
    pub fn with_transform(mut self, transform: Affine) -> Self {
        self.transform = transform;
        self
    }

    /// Sets the transform to a translation by `offset`.
    pub fn with_offset(mut self, offset: Offset) -> Self {
        self.transform = Affine::translate(offset);
        self
    }

    /// Sets the paint clip for descendants.
    pub fn with_paint_clip(mut self, clip: Rect) -> Self {
        self.paint_clip = Some(clip);
        self
    }

    /// Sets the semantics clip for descendants.
    pub fn with_semantics_clip(mut self, clip: Rect) -> Self {
        self.semantics_clip = Some(clip);
        self
    }

    /// Excludes all descendants.
    pub fn excluding_descendants(mut self) -> Self {
        self.exclude_descendants = true;
        self
    }
}

/// Why a [`SemanticsTreeBuilder`] could not produce an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticsBuildError {
    /// Nothing was pushed.
    Empty,
    /// `pop` was called with no open element.
    UnbalancedPop,
    /// An element was pushed after the root was closed. A build has one root.
    SecondRoot,
    /// `finish` was called with this many elements still open.
    Unclosed(usize),
}

impl fmt::Display for SemanticsBuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("no element was pushed"),
            Self::UnbalancedPop => f.write_str("pop called with no open element"),
            Self::SecondRoot => f.write_str("element pushed after the root was closed"),
            Self::Unclosed(n) => write!(f, "{n} elements still open at finish"),
        }
    }
}

impl std::error::Error for SemanticsBuildError {}

/// A validated build: elements in depth-first pre-order with parent links.
///
/// Element 0 is the root. Produced by [`SemanticsTreeBuilder::finish`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SemanticsInput {
    pub(crate) elements: Vec<SemanticsElement>,
    pub(crate) parents: Vec<Option<usize>>,
    pub(crate) children: Vec<Vec<usize>>,
}

impl SemanticsInput {
    /// The elements in pre-order.
    pub fn elements(&self) -> &[SemanticsElement] {
        &self.elements
    }

    /// The parent of element `index`.
    pub fn parent(&self, index: usize) -> Option<usize> {
        self.parents.get(index).copied().flatten()
    }

    /// The children of element `index`, in paint order.
    pub fn children(&self, index: usize) -> &[usize] {
        self.children.get(index).map_or(&[], Vec::as_slice)
    }
}

/// Records a pre-order stream of elements into a [`SemanticsInput`].
///
/// The render layer walks its tree in paint order (Flutter's
/// `visitChildrenForSemantics`), calling [`push`](Self::push) when it enters
/// an object and [`pop`](Self::pop) when it leaves it. Nothing refers back to
/// the render tree. Errors are recorded and reported by
/// [`finish`](Self::finish); calls after the first error are ignored.
///
/// ```
/// # use molt_core::{Offset, Rect};
/// # use molt_semantics::{SemanticsElement, SemanticsTreeBuilder};
/// let mut b = SemanticsTreeBuilder::new();
/// b.push(SemanticsElement::new(1, Rect::from_ltwh(0.0, 0.0, 800.0, 600.0)));
/// b.leaf(SemanticsElement::new(2, Rect::from_ltwh(0.0, 0.0, 100.0, 40.0)).with_offset(Offset::new(10.0, 10.0)));
/// b.pop();
/// let input = b.finish().unwrap();
/// assert_eq!(input.elements().len(), 2);
/// ```
#[derive(Debug, Default)]
pub struct SemanticsTreeBuilder {
    input: SemanticsInput,
    stack: Vec<usize>,
    error: Option<SemanticsBuildError>,
}

impl SemanticsTreeBuilder {
    /// An empty builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Opens `element` as a child of the currently open element (or as the
    /// root).
    pub fn push(&mut self, element: SemanticsElement) {
        if self.error.is_some() {
            return;
        }
        let parent = self.stack.last().copied();
        if parent.is_none() && !self.input.elements.is_empty() {
            self.error = Some(SemanticsBuildError::SecondRoot);
            return;
        }
        let index = self.input.elements.len();
        self.input.elements.push(element);
        self.input.parents.push(parent);
        self.input.children.push(Vec::new());
        if let Some(p) = parent
            && let Some(list) = self.input.children.get_mut(p)
        {
            list.push(index);
        }
        self.stack.push(index);
    }

    /// Closes the most recently opened element.
    pub fn pop(&mut self) {
        if self.error.is_some() {
            return;
        }
        if self.stack.pop().is_none() {
            self.error = Some(SemanticsBuildError::UnbalancedPop);
        }
    }

    /// Pushes and immediately pops `element`.
    pub fn leaf(&mut self, element: SemanticsElement) {
        self.push(element);
        self.pop();
    }

    /// Number of elements pushed so far.
    pub fn len(&self) -> usize {
        self.input.elements.len()
    }

    /// Whether nothing was pushed.
    pub fn is_empty(&self) -> bool {
        self.input.elements.is_empty()
    }

    /// The finished input.
    ///
    /// # Errors
    ///
    /// The first [`SemanticsBuildError`] recorded, or `Empty` / `Unclosed`.
    pub fn finish(self) -> Result<SemanticsInput, SemanticsBuildError> {
        if let Some(e) = self.error {
            return Err(e);
        }
        if self.input.elements.is_empty() {
            return Err(SemanticsBuildError::Empty);
        }
        if !self.stack.is_empty() {
            return Err(SemanticsBuildError::Unclosed(self.stack.len()));
        }
        Ok(self.input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(key: u64) -> SemanticsElement {
        SemanticsElement::new(key, Rect::from_ltwh(0.0, 0.0, 10.0, 10.0))
    }

    #[test]
    fn records_preorder_with_parents() {
        let mut b = SemanticsTreeBuilder::new();
        b.push(el(1));
        b.push(el(2));
        b.leaf(el(3));
        b.pop();
        b.leaf(el(4));
        b.pop();
        let input = b.finish().unwrap();
        let keys: Vec<u64> = input.elements().iter().map(|e| e.key).collect();
        assert_eq!(keys, [1, 2, 3, 4]);
        assert_eq!(input.parent(0), None);
        assert_eq!(input.parent(2), Some(1));
        assert_eq!(input.children(0), &[1, 3]);
        assert_eq!(input.children(9), &[] as &[usize]);
    }

    #[test]
    fn errors() {
        assert_eq!(
            SemanticsTreeBuilder::new().finish(),
            Err(SemanticsBuildError::Empty)
        );
        let mut b = SemanticsTreeBuilder::new();
        b.pop();
        b.push(el(1));
        assert_eq!(b.finish(), Err(SemanticsBuildError::UnbalancedPop));
        let mut b = SemanticsTreeBuilder::new();
        b.leaf(el(1));
        b.leaf(el(2));
        assert_eq!(b.finish(), Err(SemanticsBuildError::SecondRoot));
        let mut b = SemanticsTreeBuilder::new();
        b.push(el(1));
        b.push(el(2));
        assert_eq!(b.finish(), Err(SemanticsBuildError::Unclosed(2)));
        assert_eq!(
            SemanticsBuildError::Unclosed(2).to_string(),
            "2 elements still open at finish"
        );
    }
}
