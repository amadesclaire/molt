//! Error types.

use std::fmt;

use molt_render::{LayoutError, PaintError, TreeError};

use crate::element::ElementId;
use crate::key::{GlobalKey, Key};

/// A problem found while building. The build carries on and leaves the tree
/// consistent; the first error of a build is returned at its end.
#[derive(Clone, Debug, PartialEq)]
pub enum BuildError {
    /// Two widgets in the tree carry the same global key in one build. The
    /// second one gets a fresh element that is not registered for the key.
    DuplicateGlobalKey(GlobalKey),
    /// Two children of one multi-child widget carry equal keys.
    DuplicateKey(Key),
    /// `set_state` was called for an element while its own state was in use,
    /// during its `build` or another of its state methods. The call was
    /// ignored.
    SetStateDuringBuild(ElementId),
    /// More than one parent data widget sits between a render object and its
    /// render parent. Only the nearest one is applied.
    MultipleParentData(ElementId),
    /// The element tree refused an operation. This indicates a framework bug.
    ElementTree(TreeError),
    /// The render tree refused an operation. This indicates a framework bug.
    RenderTree(TreeError),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateGlobalKey(key) => write!(f, "duplicate global key {key:?} in one build"),
            Self::DuplicateKey(key) => write!(f, "duplicate key {key:?} among the children of one widget"),
            Self::SetStateDuringBuild(id) => {
                write!(
                    f,
                    "set_state called for element {id:?} while its state was in use"
                )
            }
            Self::MultipleParentData(id) => {
                write!(f, "more than one parent data widget applies to element {id:?}")
            }
            Self::ElementTree(e) => write!(f, "element tree refused an operation: {e}"),
            Self::RenderTree(e) => write!(f, "render tree refused an operation: {e}"),
        }
    }
}

impl std::error::Error for BuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ElementTree(e) | Self::RenderTree(e) => Some(e),
            _ => None,
        }
    }
}

/// The first error of a frame produced by
/// [`BuildOwner::pump`](crate::BuildOwner::pump).
#[derive(Clone, Debug, PartialEq)]
pub enum FrameError {
    /// The build phase reported an error.
    Build(BuildError),
    /// Layout reported an error.
    Layout(LayoutError),
    /// Paint reported an error.
    Paint(PaintError),
    /// The frame's build and layout loop (lazy children, layout builders,
    /// scroll position corrections) still had work after `rounds` rounds.
    /// The frame painted what it had; the next frame carries on.
    LayoutDidNotSettle {
        /// The rounds run.
        rounds: usize,
    },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Build(e) => write!(f, "build failed: {e}"),
            Self::Layout(e) => write!(f, "layout failed: {e}"),
            Self::Paint(e) => write!(f, "paint failed: {e}"),
            Self::LayoutDidNotSettle { rounds } => {
                write!(f, "build and layout did not settle in {rounds} rounds")
            }
        }
    }
}

impl std::error::Error for FrameError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Build(e) => Some(e),
            Self::Layout(e) => Some(e),
            Self::Paint(e) => Some(e),
            Self::LayoutDidNotSettle { .. } => None,
        }
    }
}

impl From<BuildError> for FrameError {
    fn from(e: BuildError) -> Self {
        Self::Build(e)
    }
}

impl From<LayoutError> for FrameError {
    fn from(e: LayoutError) -> Self {
        Self::Layout(e)
    }
}

impl From<PaintError> for FrameError {
    fn from(e: PaintError) -> Self {
        Self::Paint(e)
    }
}
