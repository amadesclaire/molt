//! Flutter's `Card`, with the three Material 3 variants.

use molt_core::{BorderRadius, Clip, Color, EdgeInsets};
use molt_paint::BorderSide;
use molt_widgets::{BuildCx, IntoWidget, Padding, StatelessWidget, Widget};

use crate::material::{Material, MaterialType};
use crate::shape::MaterialShape;
use crate::theme::Theme;

/// Default margin around a card.
pub const CARD_MARGIN: f64 = 4.0;
/// Default corner radius of a card.
pub const CARD_RADIUS: f64 = 12.0;

/// The Material 3 card variants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardVariant {
    /// Lifted, on `surface_container_low`.
    #[default]
    Elevated,
    /// Flat, on `surface_container_highest`.
    Filled,
    /// Flat with an `outline_variant` border, on `surface`.
    Outlined,
}

/// A panel of related content with rounded corners. Flutter's `Card`
/// (with `Card.filled` and `Card.outlined`).
#[derive(Clone, Debug)]
pub struct Card {
    /// The variant.
    pub variant: CardVariant,
    /// Background color.
    pub color: Option<Color>,
    /// Shadow color.
    pub shadow_color: Option<Color>,
    /// Elevation.
    pub elevation: Option<f64>,
    /// Shape.
    pub shape: Option<MaterialShape>,
    /// Outline.
    pub side: Option<BorderSide>,
    /// Space around the card.
    pub margin: Option<EdgeInsets>,
    /// Clipping of the content.
    pub clip_behavior: Option<Clip>,
    /// The content.
    pub child: Option<Widget>,
}

impl Card {
    /// An elevated card.
    pub fn new<M>(child: impl IntoWidget<M>) -> Self {
        Self::variant(CardVariant::Elevated, child)
    }

    /// A filled card.
    pub fn filled<M>(child: impl IntoWidget<M>) -> Self {
        Self::variant(CardVariant::Filled, child)
    }

    /// An outlined card.
    pub fn outlined<M>(child: impl IntoWidget<M>) -> Self {
        Self::variant(CardVariant::Outlined, child)
    }

    fn variant<M>(variant: CardVariant, child: impl IntoWidget<M>) -> Self {
        Self {
            variant,
            color: None,
            shadow_color: None,
            elevation: None,
            shape: None,
            side: None,
            margin: None,
            clip_behavior: None,
            child: Some(child.into_widget()),
        }
    }

    /// Sets the background color.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Sets the elevation.
    pub fn elevation(mut self, elevation: f64) -> Self {
        self.elevation = Some(elevation);
        self
    }

    /// Sets the shape.
    pub fn shape(mut self, shape: MaterialShape) -> Self {
        self.shape = Some(shape);
        self
    }

    /// Sets the margin.
    pub fn margin(mut self, margin: EdgeInsets) -> Self {
        self.margin = Some(margin);
        self
    }

    /// Sets the clipping.
    pub fn clip_behavior(mut self, clip: Clip) -> Self {
        self.clip_behavior = Some(clip);
        self
    }
}

impl StatelessWidget for Card {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let theme = Theme::of(cx);
        let scheme = &theme.color_scheme;
        let ct = &theme.card_theme;
        let (color, elevation, side) = match self.variant {
            CardVariant::Elevated => (scheme.surface_container_low, 1.0, None),
            CardVariant::Filled => (scheme.surface_container_highest, 0.0, None),
            CardVariant::Outlined => (
                scheme.surface,
                0.0,
                Some(BorderSide::new(scheme.outline_variant, 1.0)),
            ),
        };
        let mut material = Material::of_type(MaterialType::Card)
            .color(self.color.or(ct.color).unwrap_or(color))
            .shadow_color(self.shadow_color.or(ct.shadow_color).unwrap_or(scheme.shadow))
            .elevation(self.elevation.or(ct.elevation).unwrap_or(elevation))
            .shape(self.shape.or(ct.shape).unwrap_or(MaterialShape::RoundedRectangle(
                BorderRadius::circular(CARD_RADIUS),
            )))
            .clip_behavior(self.clip_behavior.or(ct.clip_behavior).unwrap_or(Clip::None));
        if let Some(tint) = ct.surface_tint_color {
            material = material.surface_tint_color(tint);
        }
        material.side = self.side.or(side);
        if let Some(child) = &self.child {
            material = material.child(child.clone());
        }
        Padding::new(self.margin.or(ct.margin).unwrap_or(EdgeInsets::all(CARD_MARGIN)))
            .child(material)
            .into_widget()
    }
}
