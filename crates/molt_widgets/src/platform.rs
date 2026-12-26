//! [`TargetPlatform`]: which platform's conventions widgets follow, such as
//! the editing shortcuts. Flutter's `TargetPlatform` and
//! `defaultTargetPlatform`, overridable for a subtree with
//! [`DefaultTargetPlatform`].

use crate::context::BuildCx;
use crate::widget::{InheritedWidget, IntoWidget, Widget};

/// A platform whose conventions widgets follow. Flutter's `TargetPlatform`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TargetPlatform {
    /// Android.
    Android,
    /// Fuchsia.
    Fuchsia,
    /// iOS.
    IOS,
    /// Linux.
    Linux,
    /// macOS.
    MacOS,
    /// Windows.
    Windows,
}

impl TargetPlatform {
    /// The platform this program was compiled for. Flutter's
    /// `defaultTargetPlatform`; Linux for targets Flutter does not know.
    pub const fn host() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOS
        } else if cfg!(target_os = "ios") {
            Self::IOS
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "android") {
            Self::Android
        } else if cfg!(target_os = "fuchsia") {
            Self::Fuchsia
        } else {
            Self::Linux
        }
    }

    /// Whether the platform follows Apple's conventions (meta for command
    /// shortcuts, option for words).
    pub const fn is_apple(self) -> bool {
        matches!(self, Self::MacOS | Self::IOS)
    }

    /// Whether the platform is a desktop one, used with a mouse and a
    /// hardware keyboard first.
    pub const fn is_desktop(self) -> bool {
        matches!(self, Self::Linux | Self::MacOS | Self::Windows)
    }

    /// The platform of the nearest [`DefaultTargetPlatform`] above `cx`, or
    /// [`host`](Self::host). Registers a dependency.
    pub fn of(cx: &mut BuildCx<'_>) -> Self {
        cx.depend_on::<DefaultTargetPlatform>()
            .map_or_else(Self::host, |w| w.platform)
    }
}

impl Default for TargetPlatform {
    fn default() -> Self {
        Self::host()
    }
}

/// Sets the [`TargetPlatform`] for a subtree, as Flutter's
/// `Theme.platform` or `debugDefaultTargetPlatformOverride` do.
#[derive(Clone, Debug)]
pub struct DefaultTargetPlatform {
    /// The platform.
    pub platform: TargetPlatform,
    /// The subtree.
    pub child: Widget,
}

impl DefaultTargetPlatform {
    /// `platform` for `child`.
    pub fn new<M>(platform: TargetPlatform, child: impl IntoWidget<M>) -> Self {
        Self {
            platform,
            child: child.into_widget(),
        }
    }
}

impl InheritedWidget for DefaultTargetPlatform {
    fn child(&self) -> &Widget {
        &self.child
    }

    fn update_should_notify(&self, old: &Self) -> bool {
        self.platform != old.platform
    }
}
