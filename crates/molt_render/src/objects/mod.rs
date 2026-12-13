//! Built-in render objects.

mod align;
mod child_layout;
mod clip;
mod colored_box;
mod constrained_box;
mod decorated_box;
mod fitted_box;
mod flex;
mod ignore_pointer;
mod intrinsic;
mod opacity;
mod padding;
#[cfg(test)]
mod protocol_tests;
pub mod proxy;
mod repaint_boundary;
mod sizing;
mod stack;
mod transform;
mod wrap;

pub use align::RenderPositionedBox;
pub use clip::{PathClipper, RenderClipOval, RenderClipPath, RenderClipRRect, RenderClipRect};
pub use colored_box::RenderColoredBox;
pub use constrained_box::RenderConstrainedBox;
pub use decorated_box::{DecorationPosition, RenderDecoratedBox};
pub use fitted_box::RenderFittedBox;
pub use flex::{FlexParentData, RenderFlex};
pub use ignore_pointer::{RenderAbsorbPointer, RenderIgnorePointer};
pub use intrinsic::{RenderIntrinsicHeight, RenderIntrinsicWidth};
pub use opacity::RenderOpacity;
pub use padding::RenderPadding;
pub use repaint_boundary::RenderRepaintBoundary;
pub use sizing::{
    RenderAspectRatio, RenderConstrainedOverflowBox, RenderFractionallySizedBox, RenderLimitedBox,
    RenderOffstage, RenderSizedOverflowBox,
};
pub use stack::{RenderIndexedStack, RenderStack, StackParentData};
pub use transform::{RenderFractionalTranslation, RenderRotatedBox, RenderTransform};
pub use wrap::{RenderWrap, WrapAlignment, WrapCrossAlignment};
