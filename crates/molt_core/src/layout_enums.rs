//! Small enums that configure flex, stack and clipping behavior.
//!
//! These are plain data for render objects to read. Each mirrors the Flutter
//! enum of the same name. Where a Flutter widget has an obvious default for
//! the setting, the Rust type uses it as its [`Default`].

/// How children are placed along the main axis of a flex layout.
///
/// Mirrors Flutter's `MainAxisAlignment`. Defaults to
/// [`Start`](Self::Start), as `Row` and `Column` do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MainAxisAlignment {
    /// Pack children toward the start of the main axis.
    #[default]
    Start,
    /// Pack children toward the end of the main axis.
    End,
    /// Pack children in the middle of the main axis.
    Center,
    /// Spread the free space evenly between children, none before the first
    /// or after the last.
    SpaceBetween,
    /// Spread the free space evenly between children, with half of that gap
    /// before the first and after the last.
    SpaceAround,
    /// Spread the free space evenly between children and before the first
    /// and after the last.
    SpaceEvenly,
}

/// How much space a flex layout takes along its main axis.
///
/// Mirrors Flutter's `MainAxisSize`. Defaults to [`Max`](Self::Max), as
/// `Row` and `Column` do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MainAxisSize {
    /// Take only as much space as the children need.
    Min,
    /// Take as much space as the constraints allow.
    #[default]
    Max,
}

/// How children are placed along the cross axis of a flex layout.
///
/// Mirrors Flutter's `CrossAxisAlignment`. Defaults to
/// [`Center`](Self::Center), as `Row` and `Column` do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CrossAxisAlignment {
    /// Place children at the start of the cross axis.
    Start,
    /// Place children at the end of the cross axis.
    End,
    /// Center children on the cross axis.
    #[default]
    Center,
    /// Make children fill the cross axis.
    Stretch,
    /// Line children up by their text baselines. Only valid for horizontal
    /// layouts.
    Baseline,
}

/// Which way children are stacked vertically.
///
/// Mirrors Flutter's `VerticalDirection`. Defaults to
/// [`Down`](Self::Down).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VerticalDirection {
    /// Children start at the bottom and go up.
    Up,
    /// Children start at the top and go down.
    #[default]
    Down,
}

/// How a flexible child fills the space a flex layout gives it.
///
/// Mirrors Flutter's `FlexFit`. Defaults to [`Loose`](Self::Loose), as
/// `Flexible` does. `Expanded` uses [`Tight`](Self::Tight).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FlexFit {
    /// The child must fill its share of the space.
    Tight,
    /// The child may be smaller than its share of the space.
    #[default]
    Loose,
}

/// How a stack sizes its children that are not positioned.
///
/// Mirrors Flutter's `StackFit`. Defaults to [`Loose`](Self::Loose), as
/// `Stack` does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StackFit {
    /// Children may be any size up to the stack's maximum.
    #[default]
    Loose,
    /// Children are forced to the stack's largest allowed size.
    Expand,
    /// Children get the stack's own constraints unchanged.
    Passthrough,
}

/// Whether and how content outside a shape is clipped.
///
/// Mirrors Flutter's `Clip`. Defaults to [`None`](Self::None), the default
/// of most Flutter widgets that take a `clipBehavior`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Clip {
    /// Do not clip.
    #[default]
    None,
    /// Clip without anti-aliasing. Fastest, with jagged curved edges.
    HardEdge,
    /// Clip with anti-aliased edges.
    AntiAlias,
}

impl Clip {
    /// Whether this clips at all.
    pub fn clips(self) -> bool {
        self != Self::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_flutter_widgets() {
        assert_eq!(MainAxisAlignment::default(), MainAxisAlignment::Start);
        assert_eq!(MainAxisSize::default(), MainAxisSize::Max);
        assert_eq!(CrossAxisAlignment::default(), CrossAxisAlignment::Center);
        assert_eq!(VerticalDirection::default(), VerticalDirection::Down);
        assert_eq!(FlexFit::default(), FlexFit::Loose);
        assert_eq!(StackFit::default(), StackFit::Loose);
        assert_eq!(Clip::default(), Clip::None);
    }

    #[test]
    fn clip_clips() {
        assert!(!Clip::None.clips());
        assert!(Clip::HardEdge.clips());
        assert!(Clip::AntiAlias.clips());
    }
}
