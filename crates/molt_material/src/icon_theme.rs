//! Icon color, size and opacity for a subtree. Flutter's `IconThemeData`
//! and `IconTheme`.

use molt_core::Color;
use molt_widgets::{BuildCx, InheritedWidget, IntoWidget, StatelessWidget, Widget};

/// Default icon size, from Flutter's `IconThemeData.fallback()`.
pub const DEFAULT_ICON_SIZE: f64 = 24.0;

/// How icons look. Flutter's `IconThemeData`. Unset fields inherit.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IconThemeData {
    /// Icon color.
    pub color: Option<Color>,
    /// Icon size (width and height).
    pub size: Option<f64>,
    /// Extra opacity, multiplied into the color's alpha.
    pub opacity: Option<f64>,
}

impl IconThemeData {
    /// Nothing set.
    pub const fn new() -> Self {
        Self {
            color: None,
            size: None,
            opacity: None,
        }
    }

    /// Flutter's `IconThemeData.fallback()`: opaque black, size 24.
    pub const fn fallback() -> Self {
        Self {
            color: Some(Color::BLACK),
            size: Some(DEFAULT_ICON_SIZE),
            opacity: Some(1.0),
        }
    }

    /// Sets the color.
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Sets the size.
    pub const fn with_size(mut self, size: f64) -> Self {
        self.size = Some(size);
        self
    }

    /// Sets the opacity.
    pub const fn with_opacity(mut self, opacity: f64) -> Self {
        self.opacity = Some(opacity);
        self
    }

    /// `self` with every field `other` sets taken from `other`.
    #[must_use]
    pub fn merge(self, other: Self) -> Self {
        Self {
            color: other.color.or(self.color),
            size: other.size.or(self.size),
            opacity: other.opacity.or(self.opacity),
        }
    }

    /// The color with the opacity applied, black when unset.
    pub fn effective_color(&self) -> Color {
        let color = self.color.unwrap_or(Color::BLACK);
        #[allow(clippy::cast_possible_truncation)]
        match self.opacity {
            Some(o) => color.scale_alpha(o.clamp(0.0, 1.0) as f32),
            None => color,
        }
    }
}

/// Sets the icon theme of its subtree. Flutter's `IconTheme`.
#[derive(Clone, Debug)]
pub struct IconTheme {
    /// The theme. Unset fields fall back to [`IconThemeData::fallback`] in
    /// [`IconTheme::of`], not to the enclosing theme; use
    /// [`IconTheme::merge`] to extend the enclosing theme.
    pub data: IconThemeData,
    /// The subtree.
    pub child: Widget,
}

impl IconTheme {
    /// Makes `data` the icon theme of `child`.
    pub fn new<M>(data: IconThemeData, child: impl IntoWidget<M>) -> Self {
        Self {
            data,
            child: child.into_widget(),
        }
    }

    /// Extends the enclosing icon theme with `data`. Flutter's
    /// `IconTheme.merge`.
    pub fn merge<M>(data: IconThemeData, child: impl IntoWidget<M>) -> MergeIconTheme {
        MergeIconTheme {
            data,
            child: child.into_widget(),
        }
    }

    /// The icon theme in effect: the nearest one, completed with
    /// [`IconThemeData::fallback`]. Registers a dependency.
    pub fn of(cx: &mut BuildCx<'_>) -> IconThemeData {
        let data = cx.depend_on::<Self>().map(|t| t.data).unwrap_or_default();
        IconThemeData::fallback().merge(data)
    }
}

impl InheritedWidget for IconTheme {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.data != old.data
    }
}

/// An [`IconTheme`] that extends the enclosing one. Built by
/// [`IconTheme::merge`].
#[derive(Clone, Debug)]
pub struct MergeIconTheme {
    /// Fields to override.
    pub data: IconThemeData,
    /// The subtree.
    pub child: Widget,
}

impl StatelessWidget for MergeIconTheme {
    fn build(&self, cx: &mut BuildCx<'_>) -> Widget {
        let base = cx.depend_on::<IconTheme>().map(|t| t.data).unwrap_or_default();
        IconTheme::new(base.merge(self.data), self.child.clone()).into_widget()
    }
}
