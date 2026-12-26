//! [`MediaQuery`] and [`MediaQueryData`]: facts about the view that
//! widgets below read.
//!
//! Nothing installs a `MediaQuery` on its own, unlike Flutter's
//! `WidgetsApp`. A shell or app wraps its root in one (see
//! [`MediaQueryData::from_view`]), and the
//! [`WidgetTester`](crate::testing::WidgetTester) can with
//! [`pump_widget_with_media`](crate::testing::WidgetTester::pump_widget_with_media).

use molt_core::{EdgeInsets, Size};

use crate::context::BuildCx;
use crate::widget::{InheritedWidget, IntoWidget, Widget};

/// Light or dark, as the platform prefers. Flutter's `Brightness`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Brightness {
    /// Dark text on a light background.
    #[default]
    Light,
    /// Light text on a dark background.
    Dark,
}

/// Portrait or landscape. Flutter's `Orientation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// Taller than wide.
    Portrait,
    /// Wider than tall.
    Landscape,
}

impl Orientation {
    /// The orientation of `size`: landscape when wider than tall, as in
    /// Flutter.
    pub fn of_size(size: Size) -> Self {
        if size.width > size.height {
            Self::Landscape
        } else {
            Self::Portrait
        }
    }
}

/// Facts about the view. Flutter's `MediaQueryData`, reduced to the
/// fields molt has a use for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaQueryData {
    /// The view size in logical pixels.
    pub size: Size,
    /// Physical pixels per logical pixel.
    pub device_pixel_ratio: f64,
    /// How much to scale text. [`Text`](crate::Text) reads it when it has
    /// no scale of its own. Flutter's `textScaler` with a linear scale.
    pub text_scale_factor: f64,
    /// Parts of the view covered by system UI.
    pub padding: EdgeInsets,
    /// Parts of the view covered by system UI or the keyboard.
    pub view_insets: EdgeInsets,
    /// The platform's light or dark preference.
    pub platform_brightness: Brightness,
}

impl Default for MediaQueryData {
    fn default() -> Self {
        Self {
            size: Size::ZERO,
            device_pixel_ratio: 1.0,
            text_scale_factor: 1.0,
            padding: EdgeInsets::ZERO,
            view_insets: EdgeInsets::ZERO,
            platform_brightness: Brightness::Light,
        }
    }
}

impl MediaQueryData {
    /// Data for a view of `size` logical pixels at `device_pixel_ratio`,
    /// with the other fields at their defaults. Flutter's
    /// `MediaQueryData.fromView`, given the numbers directly.
    pub fn from_view(size: Size, device_pixel_ratio: f64) -> Self {
        Self {
            size,
            device_pixel_ratio,
            ..Self::default()
        }
    }

    /// The orientation of `size`.
    pub fn orientation(&self) -> Orientation {
        Orientation::of_size(self.size)
    }

    /// This data with `text_scale_factor`.
    pub fn with_text_scale_factor(mut self, factor: f64) -> Self {
        self.text_scale_factor = factor;
        self
    }

    /// This data with `padding`.
    pub fn with_padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = padding;
        self
    }

    /// This data with `platform_brightness`.
    pub fn with_platform_brightness(mut self, brightness: Brightness) -> Self {
        self.platform_brightness = brightness;
        self
    }
}

/// Makes [`MediaQueryData`] available below it. Flutter's `MediaQuery`.
/// Dependents rebuild when the data changes.
#[derive(Clone, Debug)]
pub struct MediaQuery {
    /// The data.
    pub data: MediaQueryData,
    child: Widget,
}

impl MediaQuery {
    /// `data` for `child`.
    pub fn new<M>(data: MediaQueryData, child: impl IntoWidget<M>) -> Self {
        Self {
            data,
            child: child.into_widget(),
        }
    }

    /// The nearest data, registering a dependency. Flutter's
    /// `MediaQuery.maybeOf`.
    pub fn maybe_of(cx: &mut BuildCx<'_>) -> Option<MediaQueryData> {
        cx.depend_on::<Self>().map(|m| m.data)
    }

    /// The nearest data, or the defaults when there is no `MediaQuery`
    /// (Flutter asserts). Registers a dependency.
    pub fn of(cx: &mut BuildCx<'_>) -> MediaQueryData {
        Self::maybe_of(cx).unwrap_or_default()
    }

    /// The nearest text scale factor, 1 without a `MediaQuery`. Flutter's
    /// `MediaQuery.textScalerOf`.
    pub fn text_scale_factor_of(cx: &mut BuildCx<'_>) -> f64 {
        Self::maybe_of(cx).map_or(1.0, |d| d.text_scale_factor)
    }
}

impl InheritedWidget for MediaQuery {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.data != old.data
    }
}
