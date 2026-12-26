//! The error type for GPU rendering and PNG I/O.

use std::fmt;
use std::path::PathBuf;

/// Everything that can go wrong while rendering or reading and writing PNGs.
#[derive(Debug)]
pub enum HarnessError {
    /// No wgpu adapter was found, not even a software fallback.
    NoAdapter,
    /// The adapter refused to create a device.
    RequestDevice(vello::wgpu::RequestDeviceError),
    /// Vello failed to build its renderer or to render a scene.
    Vello(vello::Error),
    /// A render target dimension was zero or too large.
    InvalidSize {
        /// Requested width in pixels.
        width: u32,
        /// Requested height in pixels.
        height: u32,
    },
    /// Mapping the readback buffer failed.
    BufferMap(String),
    /// Waiting for the GPU failed.
    Poll(vello::wgpu::PollError),
    /// A pixel buffer does not hold `width * height * 4` bytes.
    BufferSize {
        /// Expected length in bytes.
        expected: usize,
        /// Actual length in bytes.
        actual: usize,
    },
    /// A file system operation failed.
    Io {
        /// The file or directory involved.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
    /// PNG encoding failed.
    PngEncode {
        /// The file being written.
        path: PathBuf,
        /// The underlying error.
        source: png::EncodingError,
    },
    /// PNG decoding failed.
    PngDecode {
        /// The file being read.
        path: PathBuf,
        /// The underlying error.
        source: png::DecodingError,
    },
    /// A PNG decoded to a layout this crate cannot convert to RGBA8.
    UnsupportedPng {
        /// The file being read.
        path: PathBuf,
        /// What was unexpected.
        reason: &'static str,
    },
}

impl fmt::Display for HarnessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAdapter => write!(
                f,
                "no wgpu adapter found, not even a software fallback \
                 (on Linux install lavapipe: apt-get install -y mesa-vulkan-drivers)"
            ),
            Self::RequestDevice(e) => write!(f, "failed to create a wgpu device: {e}"),
            Self::Vello(e) => write!(f, "vello error: {e}"),
            Self::InvalidSize { width, height } => {
                write!(f, "invalid render target size {width}x{height}")
            }
            Self::BufferMap(e) => write!(f, "failed to map the readback buffer: {e}"),
            Self::Poll(e) => write!(f, "failed to wait for the GPU: {e}"),
            Self::BufferSize { expected, actual } => write!(
                f,
                "pixel buffer holds {actual} bytes, expected {expected} (width * height * 4)"
            ),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::PngEncode { path, source } => {
                write!(f, "failed to encode PNG {}: {source}", path.display())
            }
            Self::PngDecode { path, source } => {
                write!(f, "failed to decode PNG {}: {source}", path.display())
            }
            Self::UnsupportedPng { path, reason } => {
                write!(f, "unsupported PNG {}: {reason}", path.display())
            }
        }
    }
}

impl std::error::Error for HarnessError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::RequestDevice(e) => Some(e),
            Self::Vello(e) => Some(e),
            Self::Poll(e) => Some(e),
            Self::Io { source, .. } => Some(source),
            Self::PngEncode { source, .. } => Some(source),
            Self::PngDecode { source, .. } => Some(source),
            Self::NoAdapter
            | Self::InvalidSize { .. }
            | Self::BufferMap(_)
            | Self::UnsupportedPng { .. }
            | Self::BufferSize { .. } => None,
        }
    }
}

impl From<vello::Error> for HarnessError {
    fn from(e: vello::Error) -> Self {
        Self::Vello(e)
    }
}
