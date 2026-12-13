//! The error type of the shell.

use std::fmt;
use std::path::PathBuf;

use molt_widgets::{BuildError, FrameError};
use vello::wgpu;

/// Everything that can go wrong while running an app.
#[derive(Debug)]
#[non_exhaustive]
pub enum ShellError {
    /// Mounting or updating the root widget reported an error.
    Build(BuildError),
    /// A frame (build, layout or paint) reported an error.
    Frame(FrameError),
    /// No wgpu adapter was found, not even a software fallback.
    NoAdapter,
    /// The adapter refused to create a device.
    RequestDevice(wgpu::RequestDeviceError),
    /// Vello failed to build its renderer, create a surface, or render.
    Vello(vello::Error),
    /// The surface or render target would be empty or larger than the
    /// device allows.
    InvalidSize {
        /// Width in physical pixels.
        width: u32,
        /// Height in physical pixels.
        height: u32,
    },
    /// Waiting for the GPU failed.
    Poll(wgpu::PollError),
    /// Mapping the readback buffer failed.
    BufferMap(String),
    /// The window surface could not be used, for example because the
    /// driver reported a validation error while acquiring a frame.
    Surface(String),
    /// A command line argument was malformed.
    InvalidArgument(String),
    /// A feature of this crate that the call needs is turned off.
    FeatureDisabled(&'static str),
    /// A file system operation failed.
    Io {
        /// The file involved.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
    /// PNG encoding failed.
    #[cfg(feature = "screenshot")]
    PngEncode {
        /// The file being written.
        path: PathBuf,
        /// The underlying error.
        source: png::EncodingError,
    },
    /// The event loop could not be created or failed while running.
    #[cfg(feature = "winit")]
    EventLoop(winit::error::EventLoopError),
    /// The operating system refused to create the window.
    #[cfg(feature = "winit")]
    Os(winit::error::OsError),
}

impl fmt::Display for ShellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Build(e) => write!(f, "building the root widget failed: {e}"),
            Self::Frame(e) => write!(f, "frame failed: {e}"),
            Self::NoAdapter => f.write_str("no wgpu adapter found, not even a software fallback"),
            Self::RequestDevice(e) => write!(f, "could not create a wgpu device: {e}"),
            Self::Vello(e) => write!(f, "vello failed: {e}"),
            Self::InvalidSize { width, height } => {
                write!(f, "invalid render target size {width}x{height}")
            }
            Self::Poll(e) => write!(f, "waiting for the GPU failed: {e}"),
            Self::BufferMap(e) => write!(f, "mapping the readback buffer failed: {e}"),
            Self::Surface(e) => write!(f, "window surface error: {e}"),
            Self::InvalidArgument(e) => write!(f, "invalid argument: {e}"),
            Self::FeatureDisabled(feature) => {
                write!(f, "molt_shell was built without the `{feature}` feature")
            }
            Self::Io { path, source } => write!(f, "I/O error on {}: {source}", path.display()),
            #[cfg(feature = "screenshot")]
            Self::PngEncode { path, source } => {
                write!(f, "encoding PNG {} failed: {source}", path.display())
            }
            #[cfg(feature = "winit")]
            Self::EventLoop(e) => write!(f, "event loop error: {e}"),
            #[cfg(feature = "winit")]
            Self::Os(e) => write!(f, "could not create the window: {e}"),
        }
    }
}

impl std::error::Error for ShellError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Build(e) => Some(e),
            Self::Frame(e) => Some(e),
            Self::RequestDevice(e) => Some(e),
            Self::Vello(e) => Some(e),
            Self::Poll(e) => Some(e),
            Self::Io { source, .. } => Some(source),
            #[cfg(feature = "screenshot")]
            Self::PngEncode { source, .. } => Some(source),
            #[cfg(feature = "winit")]
            Self::EventLoop(e) => Some(e),
            #[cfg(feature = "winit")]
            Self::Os(e) => Some(e),
            Self::NoAdapter
            | Self::InvalidSize { .. }
            | Self::BufferMap(_)
            | Self::Surface(_)
            | Self::InvalidArgument(_)
            | Self::FeatureDisabled(_) => None,
        }
    }
}

impl From<BuildError> for ShellError {
    fn from(e: BuildError) -> Self {
        Self::Build(e)
    }
}

impl From<FrameError> for ShellError {
    fn from(e: FrameError) -> Self {
        Self::Frame(e)
    }
}

impl From<vello::Error> for ShellError {
    fn from(e: vello::Error) -> Self {
        Self::Vello(e)
    }
}

#[cfg(feature = "winit")]
impl From<winit::error::EventLoopError> for ShellError {
    fn from(e: winit::error::EventLoopError) -> Self {
        Self::EventLoop(e)
    }
}

#[cfg(feature = "winit")]
impl From<winit::error::OsError> for ShellError {
    fn from(e: winit::error::OsError) -> Self {
        Self::Os(e)
    }
}
