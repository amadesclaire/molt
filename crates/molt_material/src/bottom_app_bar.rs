//! Flutter's `BottomAppBar`, Material 3.

use molt_core::{Color, EdgeInsets};
use molt_widgets::{BuildCx, IntoWidget, Padding, SizedBox, StatelessWidget, Widget};

use crate::material::Material;
use crate::theme::Theme;

/// Height of a Material 3 bottom app bar.
pub const BOTTOM_APP_BAR_HEIGHT: f64 = 80.0;

/// A bar at the bottom of a [`Scaffold`](crate::Scaffold), usually holding
/// icon buttons. Flutter's `BottomAppBar` with Material 3 defaults: 80
/// tall on surface container, elevation 3 without shadow, padded 16 across
/// and 12 down. The notch for a docked button is not ported.
#[derive(Clone, Debug, Default)]
pub struct BottomAppBar {
    /// The content, usually a `Row`.
    pub child: Option<Widget>,
    /// Fill; the theme's surface container when unset.
    pub color: Option<Color>,
    /// Height; 80 when unset.
    pub height: Option<f64>,
    /// Padding; 16 across and 12 down when unset.
    pub padding: Option<EdgeInsets>,
}

impl BottomAppBar {
    /// A bar showing `child`.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self {
            child: Some(child.into_widget()),
            ..Self::default()
        }
    }
}

impl StatelessWidget for BottomAppBar {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        Material::new()
            .color(self.color.unwrap_or(theme.color_scheme.surface_container))
            .elevation(3.0)
            .shadow_color(Color::TRANSPARENT)
            .child(
                SizedBox::new(f64::INFINITY, self.height.unwrap_or(BOTTOM_APP_BAR_HEIGHT)).child(
                    Padding::new(self.padding.unwrap_or(EdgeInsets::symmetric(16.0, 12.0))).child(
                        self.child
                            .clone()
                            .unwrap_or_else(|| SizedBox::shrink().into_widget()),
                    ),
                ),
            )
            .into_widget()
    }
}
