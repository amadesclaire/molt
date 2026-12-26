//! The status of an animation.

/// Where an animation is in its run. Flutter's `AnimationStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AnimationStatus {
    /// Stopped at the beginning (the controller's lower bound).
    Dismissed,
    /// Running from the beginning toward the end.
    Forward,
    /// Running from the end toward the beginning.
    Reverse,
    /// Stopped at the end (the controller's upper bound).
    Completed,
}

impl AnimationStatus {
    /// Whether the animation is running, in either direction.
    pub const fn is_animating(self) -> bool {
        matches!(self, Self::Forward | Self::Reverse)
    }

    /// Whether the animation is stopped at the end.
    pub const fn is_completed(self) -> bool {
        matches!(self, Self::Completed)
    }

    /// Whether the animation is stopped at the beginning.
    pub const fn is_dismissed(self) -> bool {
        matches!(self, Self::Dismissed)
    }

    /// Whether the animation is running forward or stopped at the end.
    pub const fn is_forward_or_completed(self) -> bool {
        matches!(self, Self::Forward | Self::Completed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predicates() {
        use AnimationStatus::{Completed, Dismissed, Forward, Reverse};
        assert!(!Dismissed.is_animating() && Forward.is_animating());
        assert!(Reverse.is_animating() && !Completed.is_animating());
        assert!(Completed.is_completed() && !Forward.is_completed());
        assert!(Dismissed.is_dismissed() && !Reverse.is_dismissed());
        assert!(Forward.is_forward_or_completed() && Completed.is_forward_or_completed());
        assert!(!Reverse.is_forward_or_completed() && !Dismissed.is_forward_or_completed());
    }
}
