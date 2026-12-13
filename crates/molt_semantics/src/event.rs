//! One-off accessibility events. Mirrors Flutter's `semantics_event.dart`.

use molt_core::TextDirection;

use crate::node::NodeId;

/// How urgently an announcement interrupts. Mirrors Flutter's `Assertiveness`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Assertiveness {
    /// Waits for the screen reader to finish what it is saying.
    #[default]
    Polite,
    /// Interrupts.
    Assertive,
}

/// An event sent to the platform outside the tree update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SemanticsEvent {
    /// Read `message` out (Flutter's `AnnounceSemanticsEvent`).
    Announce {
        /// The text.
        message: String,
        /// Its direction.
        text_direction: TextDirection,
        /// How urgently.
        assertiveness: Assertiveness,
    },
    /// Node `node_id` was tapped (`TapSemanticEvent`), for platform feedback.
    Tap {
        /// The node.
        node_id: NodeId,
    },
    /// Node `node_id` was long pressed (`LongPressSemanticsEvent`).
    LongPress {
        /// The node.
        node_id: NodeId,
    },
    /// Node `node_id` took input focus (`FocusSemanticEvent`).
    Focus {
        /// The node.
        node_id: NodeId,
    },
    /// A tooltip appeared (`TooltipSemanticsEvent`).
    Tooltip {
        /// The tooltip text.
        message: String,
    },
}

impl SemanticsEvent {
    /// A polite announcement.
    pub fn announce(message: impl Into<String>, text_direction: TextDirection) -> Self {
        Self::Announce {
            message: message.into(),
            text_direction,
            assertiveness: Assertiveness::Polite,
        }
    }

    /// Flutter's event type string, as sent over the platform channel.
    pub const fn type_name(&self) -> &'static str {
        match self {
            Self::Announce { .. } => "announce",
            Self::Tap { .. } => "tap",
            Self::LongPress { .. } => "longPress",
            Self::Focus { .. } => "focus",
            Self::Tooltip { .. } => "tooltip",
        }
    }

    /// The node the event is about, if any.
    pub const fn node_id(&self) -> Option<NodeId> {
        match self {
            Self::Tap { node_id } | Self::LongPress { node_id } | Self::Focus { node_id } => Some(*node_id),
            Self::Announce { .. } | Self::Tooltip { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_names_and_nodes() {
        let a = SemanticsEvent::announce("Saved", TextDirection::Ltr);
        assert_eq!(a.type_name(), "announce");
        assert_eq!(a.node_id(), None);
        assert!(matches!(
            a,
            SemanticsEvent::Announce {
                assertiveness: Assertiveness::Polite,
                ..
            }
        ));
        let t = SemanticsEvent::Tap { node_id: NodeId(3) };
        assert_eq!(t.type_name(), "tap");
        assert_eq!(t.node_id(), Some(NodeId(3)));
        assert_eq!(SemanticsEvent::LongPress { node_id: NodeId(1) }.type_name(), "longPress");
        assert_eq!(SemanticsEvent::Focus { node_id: NodeId(1) }.type_name(), "focus");
        assert_eq!(
            SemanticsEvent::Tooltip {
                message: "x".into()
            }
            .type_name(),
            "tooltip"
        );
    }
}
