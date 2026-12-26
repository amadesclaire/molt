//! The Material 3 type scale. Flutter's `TextTheme` and
//! `Typography.englishLike2021`.

use molt_core::Color;
use molt_text::{FontWeight, TextStyle};

/// The 15 text styles of the Material 3 type scale. Flutter's `TextTheme`.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)] // The style names are the documentation.
pub struct TextTheme {
    pub display_large: TextStyle,
    pub display_medium: TextStyle,
    pub display_small: TextStyle,
    pub headline_large: TextStyle,
    pub headline_medium: TextStyle,
    pub headline_small: TextStyle,
    pub title_large: TextStyle,
    pub title_medium: TextStyle,
    pub title_small: TextStyle,
    pub label_large: TextStyle,
    pub label_medium: TextStyle,
    pub label_small: TextStyle,
    pub body_large: TextStyle,
    pub body_medium: TextStyle,
    pub body_small: TextStyle,
}

/// A style of `size` with a line height of `line` logical pixels.
fn style(size: f64, line: f64, weight: FontWeight, letter_spacing: f64) -> TextStyle {
    TextStyle::new()
        .with_font_size(size)
        .with_height(line / size)
        .with_font_weight(weight)
        .with_letter_spacing(letter_spacing)
}

impl TextTheme {
    /// The Material 3 (2021) type scale with no color: size, line height,
    /// weight and letter spacing per role, from Flutter's
    /// `Typography.englishLike2021`.
    pub fn material_2021() -> Self {
        let regular = FontWeight::W400;
        let medium = FontWeight::W500;
        Self {
            display_large: style(57.0, 64.0, regular, -0.25),
            display_medium: style(45.0, 52.0, regular, 0.0),
            display_small: style(36.0, 44.0, regular, 0.0),
            headline_large: style(32.0, 40.0, regular, 0.0),
            headline_medium: style(28.0, 36.0, regular, 0.0),
            headline_small: style(24.0, 32.0, regular, 0.0),
            title_large: style(22.0, 28.0, regular, 0.0),
            title_medium: style(16.0, 24.0, medium, 0.15),
            title_small: style(14.0, 20.0, medium, 0.1),
            label_large: style(14.0, 20.0, medium, 0.1),
            label_medium: style(12.0, 16.0, medium, 0.5),
            label_small: style(11.0, 16.0, medium, 0.5),
            body_large: style(16.0, 24.0, regular, 0.5),
            body_medium: style(14.0, 20.0, regular, 0.25),
            body_small: style(12.0, 16.0, regular, 0.4),
        }
    }

    /// The type scale with every style colored `color`, as Flutter's
    /// `Typography.material2021` colors its text themes with the scheme's
    /// `onSurface`.
    pub fn colored(color: Color) -> Self {
        Self::material_2021().apply_color(color)
    }

    /// Every style with its color set to `color`.
    pub fn apply_color(&self, color: Color) -> Self {
        self.map(|s| s.clone().with_color(color))
    }

    /// Applies `f` to every style.
    pub fn map(&self, f: impl Fn(&TextStyle) -> TextStyle) -> Self {
        Self {
            display_large: f(&self.display_large),
            display_medium: f(&self.display_medium),
            display_small: f(&self.display_small),
            headline_large: f(&self.headline_large),
            headline_medium: f(&self.headline_medium),
            headline_small: f(&self.headline_small),
            title_large: f(&self.title_large),
            title_medium: f(&self.title_medium),
            title_small: f(&self.title_small),
            label_large: f(&self.label_large),
            label_medium: f(&self.label_medium),
            label_small: f(&self.label_small),
            body_large: f(&self.body_large),
            body_medium: f(&self.body_medium),
            body_small: f(&self.body_small),
        }
    }

    /// Each style of `self` merged with the same style of `other`, `other`
    /// winning where it sets a field. Flutter's `TextTheme.merge`.
    pub fn merge(&self, other: &Self) -> Self {
        Self {
            display_large: self.display_large.merge(&other.display_large),
            display_medium: self.display_medium.merge(&other.display_medium),
            display_small: self.display_small.merge(&other.display_small),
            headline_large: self.headline_large.merge(&other.headline_large),
            headline_medium: self.headline_medium.merge(&other.headline_medium),
            headline_small: self.headline_small.merge(&other.headline_small),
            title_large: self.title_large.merge(&other.title_large),
            title_medium: self.title_medium.merge(&other.title_medium),
            title_small: self.title_small.merge(&other.title_small),
            label_large: self.label_large.merge(&other.label_large),
            label_medium: self.label_medium.merge(&other.label_medium),
            label_small: self.label_small.merge(&other.label_small),
            body_large: self.body_large.merge(&other.body_large),
            body_medium: self.body_medium.merge(&other.body_medium),
            body_small: self.body_small.merge(&other.body_small),
        }
    }
}

impl Default for TextTheme {
    fn default() -> Self {
        Self::material_2021()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_scale_values() {
        let t = TextTheme::material_2021();
        assert_eq!(t.label_large.font_size, Some(14.0));
        assert_eq!(t.label_large.font_weight, Some(FontWeight::W500));
        assert_eq!(t.body_large.font_size, Some(16.0));
        assert_eq!(t.body_large.height, Some(1.5));
        assert_eq!(t.display_large.letter_spacing, Some(-0.25));
        assert_eq!(t.title_large.font_size, Some(22.0));
    }
}
