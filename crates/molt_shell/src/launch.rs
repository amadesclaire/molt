//! Starting an app: window settings, command line options, screenshots.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use molt_core::{Color, Offset, Size};
use molt_widgets::IntoWidget;

use crate::{AppConfig, ShellError};

/// The environment variable that asks [`run_or_screenshot`] for a
/// screenshot instead of a window. Its value is the PNG path.
pub const SCREENSHOT_ENV: &str = "MOLT_SCREENSHOT";

/// Settings for the app window.
///
/// One window per app: multiple windows are not supported yet.
#[derive(Clone, Debug, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent window switches, as in winit"
)]
pub struct WindowConfig {
    /// The window title.
    pub title: String,
    /// The initial inner size in logical pixels. Also the screenshot size.
    pub size: Size,
    /// Whether the user can resize the window.
    pub resizable: bool,
    /// The smallest inner size the user can resize to, logical pixels.
    pub min_size: Option<Size>,
    /// The largest inner size the user can resize to, logical pixels.
    pub max_size: Option<Size>,
    /// Where to put the window's top left corner on the desktop, logical
    /// pixels. `None` lets the platform choose. Ignored on Wayland.
    pub position: Option<Offset>,
    /// Whether the window has the platform's title bar and borders.
    pub decorations: bool,
    /// Whether the window may be see-through where the app draws with
    /// alpha (use a translucent `background`). The compositor and the GPU
    /// surface must support it.
    pub transparent: bool,
    /// Whether the window stays above other windows.
    pub always_on_top: bool,
    /// Whether to load the platform's UI font at startup (feature
    /// `system-fonts`) and make it the default family. The bundled test
    /// fonts stay registered as a fallback. Screenshots never load system
    /// fonts, so they look the same on every machine.
    pub system_fonts: bool,
    /// The color the window is cleared to behind the app.
    pub background: Color,
    /// Close the window after presenting this many frames. For smoke tests
    /// and demos; `None` runs until the user closes the window.
    pub exit_after_frames: Option<u64>,
}

impl Default for WindowConfig {
    /// A resizable 800 x 600 window titled "molt" on white.
    fn default() -> Self {
        Self {
            title: "molt".to_owned(),
            size: Size::new(800.0, 600.0),
            resizable: true,
            min_size: None,
            max_size: None,
            position: None,
            decorations: true,
            transparent: false,
            always_on_top: false,
            system_fonts: true,
            background: Color::WHITE,
            exit_after_frames: None,
        }
    }
}

impl WindowConfig {
    /// A default config with `title` and logical `size`.
    pub fn new(title: impl Into<String>, size: Size) -> Self {
        Self {
            title: title.into(),
            size,
            ..Self::default()
        }
    }

    /// The [`AppConfig`] for a surface of this window's logical size at
    /// `scale_factor`.
    pub fn app_config(&self, scale_factor: f64) -> AppConfig {
        AppConfig {
            logical_size: self.size,
            scale_factor,
            background: self.background,
        }
    }
}

/// How an example or app was asked to run, parsed from the command line
/// and environment by [`LaunchOptions::from_env`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaunchOptions {
    /// Render one frame to this PNG instead of opening a window
    /// (`--screenshot <path>` or [`SCREENSHOT_ENV`]).
    pub screenshot: Option<PathBuf>,
    /// The scale factor of the screenshot (`--scale <factor>`, default 1).
    pub scale_factor: f64,
    /// Close the window after this many presented frames (`--frames <n>`).
    pub exit_after_frames: Option<u64>,
}

impl LaunchOptions {
    /// Parses the process arguments and [`SCREENSHOT_ENV`]. An argument
    /// wins over the environment.
    ///
    /// # Errors
    ///
    /// [`ShellError::InvalidArgument`] for a malformed or unknown argument.
    pub fn from_env() -> Result<Self, ShellError> {
        Self::parse(std::env::args_os().skip(1), std::env::var_os(SCREENSHOT_ENV))
    }

    /// Parses `args` (without the program name) and an optional screenshot
    /// path from the environment. Accepts `--screenshot <path>`,
    /// `--screenshot=<path>`, `--scale <factor>` and `--frames <n>`.
    ///
    /// # Errors
    ///
    /// [`ShellError::InvalidArgument`] for a malformed or unknown argument.
    pub fn parse(
        args: impl IntoIterator<Item = OsString>,
        env_screenshot: Option<OsString>,
    ) -> Result<Self, ShellError> {
        let mut options = Self {
            screenshot: env_screenshot.filter(|p| !p.is_empty()).map(PathBuf::from),
            scale_factor: 1.0,
            exit_after_frames: None,
        };
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let text = arg.to_string_lossy().into_owned();
            let (name, inline) = match text.split_once('=') {
                Some((name, value)) if name.starts_with("--") => (name.to_owned(), Some(value.to_owned())),
                _ => (text.clone(), None),
            };
            let mut value = |name: &str| -> Result<OsString, ShellError> {
                match &inline {
                    Some(v) => Ok(OsString::from(v)),
                    None => args
                        .next()
                        .ok_or_else(|| ShellError::InvalidArgument(format!("{name} needs a value"))),
                }
            };
            match name.as_str() {
                "--screenshot" => options.screenshot = Some(PathBuf::from(value(&name)?)),
                "--scale" => {
                    let raw = value(&name)?;
                    let scale = raw
                        .to_str()
                        .and_then(|s| s.parse::<f64>().ok())
                        .filter(|s| s.is_finite() && *s > 0.0)
                        .ok_or_else(|| {
                            ShellError::InvalidArgument(format!("--scale {}", raw.to_string_lossy()))
                        })?;
                    options.scale_factor = scale;
                }
                "--frames" => {
                    let raw = value(&name)?;
                    let frames = raw.to_str().and_then(|s| s.parse::<u64>().ok()).ok_or_else(|| {
                        ShellError::InvalidArgument(format!("--frames {}", raw.to_string_lossy()))
                    })?;
                    options.exit_after_frames = Some(frames);
                }
                _ => return Err(ShellError::InvalidArgument(format!("unknown argument {text}"))),
            }
        }
        Ok(options)
    }
}

/// Runs `root` the way the command line asks: with `--screenshot <path>`
/// (or [`SCREENSHOT_ENV`]) renders one frame headless at the window's size
/// and writes it as a PNG, otherwise opens a window with [`run_app`](crate::run_app).
/// Both wrap `root` in a `MediaQuery` and `DefaultTargetPlatform` (see
/// [`AppRunner::new_in_view`](crate::AppRunner::new_in_view)); the
/// screenshot uses the default [`ViewConfig`](crate::ViewConfig) (light).
///
/// # Errors
///
/// An argument, build, GPU, I/O or window error, or
/// [`ShellError::FeatureDisabled`] if the needed feature (`screenshot` or
/// `winit`) is off.
pub fn run_or_screenshot<M>(root: impl IntoWidget<M>, config: WindowConfig) -> Result<(), ShellError> {
    let options = LaunchOptions::from_env()?;
    match &options.screenshot {
        Some(path) => screenshot(root, &config, options.scale_factor, path),
        None => run_window(
            root,
            WindowConfig {
                exit_after_frames: options.exit_after_frames.or(config.exit_after_frames),
                ..config
            },
        ),
    }
}

#[cfg(feature = "winit")]
fn run_window<M>(root: impl IntoWidget<M>, config: WindowConfig) -> Result<(), ShellError> {
    crate::run_app(root, config)
}

#[cfg(not(feature = "winit"))]
fn run_window<M>(_root: impl IntoWidget<M>, _config: WindowConfig) -> Result<(), ShellError> {
    Err(ShellError::FeatureDisabled("winit"))
}

#[cfg(feature = "screenshot")]
fn screenshot<M>(
    root: impl IntoWidget<M>,
    config: &WindowConfig,
    scale_factor: f64,
    path: &Path,
) -> Result<(), ShellError> {
    let mut app = crate::HeadlessApp::new_in_view(
        root,
        config.app_config(scale_factor),
        crate::ViewConfig::default(),
    )?;
    let (pixels, width, height) = app.render_to_rgba()?;
    write_png(path, &pixels, width, height)
}

#[cfg(not(feature = "screenshot"))]
fn screenshot<M>(
    _root: impl IntoWidget<M>,
    _config: &WindowConfig,
    _scale_factor: f64,
    _path: &Path,
) -> Result<(), ShellError> {
    Err(ShellError::FeatureDisabled("screenshot"))
}

/// Writes tightly packed RGBA8 pixels as a PNG file.
///
/// # Errors
///
/// [`ShellError::InvalidSize`] if `rgba` is not `width * height * 4` bytes,
/// or an I/O or encoding error.
#[cfg(feature = "screenshot")]
pub fn write_png(path: impl AsRef<Path>, rgba: &[u8], width: u32, height: u32) -> Result<(), ShellError> {
    let path = path.as_ref();
    if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Err(ShellError::InvalidSize { width, height });
    }
    let encode_err = |source| ShellError::PngEncode {
        path: path.to_path_buf(),
        source,
    };
    let file = std::fs::File::create(path).map_err(|source| ShellError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(encode_err)?;
    writer.write_image_data(rgba).map_err(encode_err)?;
    writer.finish().map_err(encode_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str], env: Option<&str>) -> Result<LaunchOptions, ShellError> {
        LaunchOptions::parse(args.iter().map(OsString::from), env.map(OsString::from))
    }

    #[test]
    fn no_arguments_opens_a_window() {
        let o = parse(&[], None).unwrap();
        assert_eq!(o.screenshot, None);
        assert_eq!(o.scale_factor, 1.0);
        assert_eq!(o.exit_after_frames, None);
    }

    #[test]
    fn screenshot_from_argument_or_environment() {
        assert_eq!(
            parse(&["--screenshot", "a.png"], None).unwrap().screenshot,
            Some(PathBuf::from("a.png"))
        );
        assert_eq!(
            parse(&["--screenshot=b.png"], Some("env.png"))
                .unwrap()
                .screenshot,
            Some(PathBuf::from("b.png"))
        );
        assert_eq!(
            parse(&[], Some("env.png")).unwrap().screenshot,
            Some(PathBuf::from("env.png"))
        );
        assert_eq!(parse(&[], Some("")).unwrap().screenshot, None);
    }

    #[test]
    fn scale_and_frames() {
        let o = parse(&["--scale", "2", "--frames=3"], None).unwrap();
        assert_eq!(o.scale_factor, 2.0);
        assert_eq!(o.exit_after_frames, Some(3));
    }

    #[test]
    fn malformed_arguments_are_errors() {
        assert!(parse(&["--screenshot"], None).is_err());
        assert!(parse(&["--scale", "0"], None).is_err());
        assert!(parse(&["--frames", "x"], None).is_err());
        assert!(parse(&["--bogus"], None).is_err());
    }
}
