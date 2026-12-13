//! Directions used by scrolling: [`AxisDirection`], [`GrowthDirection`] and
//! [`ScrollDirection`].
//!
//! Each mirrors the Flutter enum of the same name, with Flutter's free
//! helper functions (`axisDirectionToAxis`, `axisDirectionIsReversed`,
//! `applyGrowthDirectionToAxisDirection`, ...) as methods.

use crate::geometry::Axis;

/// A direction along a horizontal or vertical axis, in which content grows
/// or scrolls.
///
/// Mirrors Flutter's `AxisDirection`. Defaults to [`Down`](Self::Down), the
/// direction of a default vertical scroll view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AxisDirection {
    /// Zero is at the bottom and positive values are above it.
    Up,
    /// Zero is on the left and positive values are to the right of it.
    Right,
    /// Zero is at the top and positive values are below it.
    #[default]
    Down,
    /// Zero is on the right and positive values are to the left of it.
    Left,
}

impl AxisDirection {
    /// The axis this direction lies on, like Flutter's `axisDirectionToAxis`.
    pub const fn axis(self) -> Axis {
        match self {
            Self::Up | Self::Down => Axis::Vertical,
            Self::Left | Self::Right => Axis::Horizontal,
        }
    }

    /// Whether this direction runs against the reading direction of its
    /// axis: [`Up`](Self::Up) and [`Left`](Self::Left). Like Flutter's
    /// `axisDirectionIsReversed`.
    pub const fn is_reversed(self) -> bool {
        matches!(self, Self::Up | Self::Left)
    }

    /// The opposite direction on the same axis, like Flutter's
    /// `flipAxisDirection`.
    pub const fn flip(self) -> Self {
        match self {
            Self::Up => Self::Down,
            Self::Right => Self::Left,
            Self::Down => Self::Up,
            Self::Left => Self::Right,
        }
    }

    /// The direction for `axis`: right or down, or left or up when
    /// `reverse` is set. Flutter's `getAxisDirectionFromAxisReverseAndDirectionality`
    /// for left-to-right text.
    pub const fn from_axis(axis: Axis, reverse: bool) -> Self {
        match (axis, reverse) {
            (Axis::Horizontal, false) => Self::Right,
            (Axis::Horizontal, true) => Self::Left,
            (Axis::Vertical, false) => Self::Down,
            (Axis::Vertical, true) => Self::Up,
        }
    }

    /// This direction, flipped when `growth` is
    /// [`Reverse`](GrowthDirection::Reverse). Flutter's
    /// `applyGrowthDirectionToAxisDirection`.
    pub const fn apply_growth_direction(self, growth: GrowthDirection) -> Self {
        match growth {
            GrowthDirection::Forward => self,
            GrowthDirection::Reverse => self.flip(),
        }
    }
}

/// Which way content grows relative to the scroll offset of a viewport.
///
/// Mirrors Flutter's `GrowthDirection`. Slivers after a viewport's center
/// grow [`Forward`](Self::Forward), slivers before it grow
/// [`Reverse`](Self::Reverse).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GrowthDirection {
    /// Content grows in the viewport's axis direction.
    #[default]
    Forward,
    /// Content grows against the viewport's axis direction.
    Reverse,
}

impl GrowthDirection {
    /// The other direction.
    pub const fn flip(self) -> Self {
        match self {
            Self::Forward => Self::Reverse,
            Self::Reverse => Self::Forward,
        }
    }
}

/// Which way the user is scrolling, relative to the positive scroll offset
/// direction.
///
/// Mirrors Flutter's `ScrollDirection`. Defaults to [`Idle`](Self::Idle).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScrollDirection {
    /// Not scrolling.
    #[default]
    Idle,
    /// Scrolling toward smaller scroll offsets: content moves in the axis
    /// direction, revealing what comes before.
    Forward,
    /// Scrolling toward larger scroll offsets.
    Reverse,
}

impl ScrollDirection {
    /// The opposite direction. [`Idle`](Self::Idle) stays idle. Flutter's
    /// `flipScrollDirection`.
    pub const fn flip(self) -> Self {
        match self {
            Self::Idle => Self::Idle,
            Self::Forward => Self::Reverse,
            Self::Reverse => Self::Forward,
        }
    }

    /// This direction, flipped when `growth` is
    /// [`Reverse`](GrowthDirection::Reverse). Flutter's
    /// `applyGrowthDirectionToScrollDirection`.
    pub const fn apply_growth_direction(self, growth: GrowthDirection) -> Self {
        match growth {
            GrowthDirection::Forward => self,
            GrowthDirection::Reverse => self.flip(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_direction_helpers() {
        assert_eq!(AxisDirection::Up.axis(), Axis::Vertical);
        assert_eq!(AxisDirection::Down.axis(), Axis::Vertical);
        assert_eq!(AxisDirection::Left.axis(), Axis::Horizontal);
        assert_eq!(AxisDirection::Right.axis(), Axis::Horizontal);
        assert!(AxisDirection::Up.is_reversed() && AxisDirection::Left.is_reversed());
        assert!(!AxisDirection::Down.is_reversed() && !AxisDirection::Right.is_reversed());
        for d in [
            AxisDirection::Up,
            AxisDirection::Right,
            AxisDirection::Down,
            AxisDirection::Left,
        ] {
            assert_eq!(d.flip().flip(), d);
            assert_ne!(d.flip(), d);
            assert_eq!(d.flip().axis(), d.axis());
            assert_eq!(d.apply_growth_direction(GrowthDirection::Forward), d);
            assert_eq!(d.apply_growth_direction(GrowthDirection::Reverse), d.flip());
            assert_eq!(AxisDirection::from_axis(d.axis(), d.is_reversed()), d);
        }
        assert_eq!(AxisDirection::default(), AxisDirection::Down);
    }

    #[test]
    fn growth_and_scroll_direction_helpers() {
        assert_eq!(GrowthDirection::Forward.flip(), GrowthDirection::Reverse);
        assert_eq!(GrowthDirection::Reverse.flip(), GrowthDirection::Forward);
        assert_eq!(ScrollDirection::Idle.flip(), ScrollDirection::Idle);
        assert_eq!(ScrollDirection::Forward.flip(), ScrollDirection::Reverse);
        assert_eq!(
            ScrollDirection::Forward.apply_growth_direction(GrowthDirection::Reverse),
            ScrollDirection::Reverse
        );
        assert_eq!(
            ScrollDirection::Reverse.apply_growth_direction(GrowthDirection::Forward),
            ScrollDirection::Reverse
        );
        assert_eq!(ScrollDirection::default(), ScrollDirection::Idle);
        assert_eq!(GrowthDirection::default(), GrowthDirection::Forward);
    }
}
