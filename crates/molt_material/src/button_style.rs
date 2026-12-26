//! Per-state visual properties of buttons. Flutter's `ButtonStyle`.

use molt_core::{Alignment, Color, EdgeInsets, Size};
use molt_paint::BorderSide;
use molt_text::TextStyle;
use molt_widgets::MouseCursor;

use crate::shape::MaterialShape;
use crate::state::{WidgetStateProperty, WidgetStates};

/// Whether a component pads itself to a 48 x 48 touch target. Flutter's
/// `MaterialTapTargetSize`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaterialTapTargetSize {
    /// At least 48 x 48 logical pixels, with the visual part centered.
    #[default]
    Padded,
    /// Only as big as the visual part.
    ShrinkWrap,
}

impl MaterialTapTargetSize {
    /// The minimum size: 48 x 48 when padded, zero otherwise.
    pub fn min_size(self) -> Size {
        match self {
            Self::Padded => Size::new(48.0, 48.0),
            Self::ShrinkWrap => Size::ZERO,
        }
    }
}

type Prop<T> = Option<WidgetStateProperty<T>>;

/// The look of a button in each interactive state. Flutter's
/// `ButtonStyle`. Unset fields fall back to the theme's style for the
/// button type, then to the Material 3 defaults.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonStyle {
    /// Label style (its color is replaced by the foreground color).
    pub text_style: Prop<TextStyle>,
    /// Fill of the button's surface.
    pub background_color: Prop<Color>,
    /// Color of the label and, unless `icon_color` is set, the icon.
    pub foreground_color: Prop<Color>,
    /// State layer color for hover, focus and press (the ink).
    pub overlay_color: Prop<Color>,
    /// Shadow color.
    pub shadow_color: Prop<Color>,
    /// Surface tint for elevation (transparent means none).
    pub surface_tint_color: Prop<Color>,
    /// Elevation of the surface.
    pub elevation: Prop<f64>,
    /// Space between the outline and the content.
    pub padding: Prop<EdgeInsets>,
    /// Smallest size of the visual button.
    pub minimum_size: Prop<Size>,
    /// Exact size (an infinite dimension means unconstrained).
    pub fixed_size: Prop<Size>,
    /// Largest size of the visual button.
    pub maximum_size: Prop<Size>,
    /// Icon color.
    pub icon_color: Prop<Color>,
    /// Icon size.
    pub icon_size: Prop<f64>,
    /// Outline stroke, `None` for no outline.
    pub side: Prop<Option<BorderSide>>,
    /// Outline shape.
    pub shape: Prop<MaterialShape>,
    /// Mouse cursor.
    pub mouse_cursor: Prop<MouseCursor>,
    /// Touch target padding.
    pub tap_target_size: Option<MaterialTapTargetSize>,
    /// Alignment of the content inside the button.
    pub alignment: Option<Alignment>,
}

macro_rules! setters {
    ($($field:ident: $ty:ty, $with:ident, $doc:literal;)*) => {
        impl ButtonStyle {
            $(
                #[doc = concat!("Sets ", $doc, " for every state.")]
                pub fn $field(mut self, value: $ty) -> Self {
                    self.$field = Some(WidgetStateProperty::all(value));
                    self
                }

                #[doc = concat!("Sets ", $doc, " per state.")]
                pub fn $with(mut self, value: WidgetStateProperty<$ty>) -> Self {
                    self.$field = Some(value);
                    self
                }
            )*
        }
    };
}

setters! {
    text_style: TextStyle, with_text_style, "the label style";
    background_color: Color, with_background_color, "the background color";
    foreground_color: Color, with_foreground_color, "the foreground color";
    overlay_color: Color, with_overlay_color, "the overlay color";
    shadow_color: Color, with_shadow_color, "the shadow color";
    surface_tint_color: Color, with_surface_tint_color, "the surface tint color";
    elevation: f64, with_elevation, "the elevation";
    padding: EdgeInsets, with_padding, "the padding";
    minimum_size: Size, with_minimum_size, "the minimum size";
    fixed_size: Size, with_fixed_size, "the fixed size";
    maximum_size: Size, with_maximum_size, "the maximum size";
    icon_color: Color, with_icon_color, "the icon color";
    icon_size: f64, with_icon_size, "the icon size";
    side: Option<BorderSide>, with_side, "the outline";
    shape: MaterialShape, with_shape, "the shape";
    mouse_cursor: MouseCursor, with_mouse_cursor, "the mouse cursor";
}

impl ButtonStyle {
    /// An empty style.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the tap target size.
    pub fn tap_target_size(mut self, size: MaterialTapTargetSize) -> Self {
        self.tap_target_size = Some(size);
        self
    }

    /// Sets the content alignment.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = Some(alignment);
        self
    }

    /// `self`, with every unset field taken from `other`. Flutter's
    /// `ButtonStyle.merge`.
    #[must_use]
    pub fn merge(&self, other: &Self) -> Self {
        macro_rules! pick {
            ($($f:ident),*) => {
                Self { $($f: self.$f.clone().or_else(|| other.$f.clone()),)* }
            };
        }
        pick!(
            text_style,
            background_color,
            foreground_color,
            overlay_color,
            shadow_color,
            surface_tint_color,
            elevation,
            padding,
            minimum_size,
            fixed_size,
            maximum_size,
            icon_color,
            icon_size,
            side,
            shape,
            mouse_cursor,
            tap_target_size,
            alignment
        )
    }

    /// Every property resolved for `states`. Unset properties get neutral
    /// values (transparent colors, zero sizes, no outline).
    pub fn resolve(&self, states: WidgetStates) -> ResolvedButtonStyle {
        fn r<T: Clone + 'static>(p: Option<&WidgetStateProperty<T>>, states: WidgetStates, default: T) -> T {
            p.map_or(default, |p| p.resolve(states))
        }
        let foreground = r(self.foreground_color.as_ref(), states, Color::BLACK);
        ResolvedButtonStyle {
            text_style: r(self.text_style.as_ref(), states, TextStyle::new()),
            background_color: r(self.background_color.as_ref(), states, Color::TRANSPARENT),
            foreground_color: foreground,
            shadow_color: r(self.shadow_color.as_ref(), states, Color::BLACK),
            surface_tint_color: r(self.surface_tint_color.as_ref(), states, Color::TRANSPARENT),
            elevation: r(self.elevation.as_ref(), states, 0.0),
            padding: r(self.padding.as_ref(), states, EdgeInsets::ZERO),
            minimum_size: r(self.minimum_size.as_ref(), states, Size::ZERO),
            fixed_size: self.fixed_size.as_ref().map(|p| p.resolve(states)),
            maximum_size: r(self.maximum_size.as_ref(), states, Size::INFINITE),
            icon_color: r(self.icon_color.as_ref(), states, foreground),
            icon_size: r(self.icon_size.as_ref(), states, 24.0),
            side: r(self.side.as_ref(), states, None),
            shape: r(self.shape.as_ref(), states, MaterialShape::Stadium),
            mouse_cursor: r(self.mouse_cursor.as_ref(), states, MouseCursor::Defer),
            tap_target_size: self.tap_target_size.unwrap_or_default(),
            alignment: self.alignment.unwrap_or(Alignment::CENTER),
        }
    }
}

/// A [`ButtonStyle`] resolved for one set of states.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)] // Same fields as `ButtonStyle`.
pub struct ResolvedButtonStyle {
    pub text_style: TextStyle,
    pub background_color: Color,
    pub foreground_color: Color,
    pub shadow_color: Color,
    pub surface_tint_color: Color,
    pub elevation: f64,
    pub padding: EdgeInsets,
    pub minimum_size: Size,
    pub fixed_size: Option<Size>,
    pub maximum_size: Size,
    pub icon_color: Color,
    pub icon_size: f64,
    pub side: Option<BorderSide>,
    pub shape: MaterialShape,
    pub mouse_cursor: MouseCursor,
    pub tap_target_size: MaterialTapTargetSize,
    pub alignment: Alignment,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::WidgetState;

    #[test]
    fn merge_prefers_self() {
        let a = ButtonStyle::new().elevation(2.0);
        let b = ButtonStyle::new().elevation(5.0).padding(EdgeInsets::all(3.0));
        let m = a.merge(&b);
        assert_eq!(m.resolve(WidgetStates::NONE).elevation, 2.0);
        assert_eq!(m.resolve(WidgetStates::NONE).padding, EdgeInsets::all(3.0));
    }

    #[test]
    fn per_state() {
        let s = ButtonStyle::new().with_elevation(WidgetStateProperty::resolve_with(|s| {
            if s.is_pressed() { 8.0 } else { 1.0 }
        }));
        assert_eq!(
            s.resolve(WidgetStates::NONE.with(WidgetState::Pressed)).elevation,
            8.0
        );
        assert_eq!(s.resolve(WidgetStates::NONE).elevation, 1.0);
    }
}
