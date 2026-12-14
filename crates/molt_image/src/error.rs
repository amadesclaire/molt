//! [`ImageError`]: why an image could not be loaded or decoded.

use std::fmt;
use std::path::PathBuf;

use crate::ImageFormat;

/// Why an image could not be loaded, decoded or resized.
///
/// Malformed, truncated or hostile input always comes back as one of these,
/// never as a panic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// The bytes do not start with the signature of a supported format.
    UnknownFormat,
    /// The format was recognized but this crate cannot decode it, or the
    /// file uses a feature of the format that the decoder does not support.
    Unsupported {
        /// The format, when it was recognized.
        format: Option<ImageFormat>,
        /// What is not supported, from the decoder.
        message: String,
    },
    /// The data is malformed or truncated.
    Decode {
        /// The format being decoded.
        format: ImageFormat,
        /// What went wrong, from the decoder.
        message: String,
    },
    /// Decoding would allocate more than the decode limit (see
    /// [`MAX_DECODED_BYTES`](crate::MAX_DECODED_BYTES)).
    LimitsExceeded,
    /// The image has a zero width or height, or no frames.
    Empty,
    /// A resize target of zero pixels was requested.
    InvalidTarget,
    /// Reading a file failed.
    Io {
        /// The file.
        path: PathBuf,
        /// The kind of failure.
        kind: std::io::ErrorKind,
        /// The operating system's message.
        message: String,
    },
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat => f.write_str("unknown or unsupported image format"),
            Self::Unsupported {
                format: Some(format),
                message,
            } => write!(f, "unsupported {format:?} image: {message}"),
            Self::Unsupported {
                format: None,
                message,
            } => write!(f, "unsupported image: {message}"),
            Self::Decode { format, message } => write!(f, "malformed {format:?} image: {message}"),
            Self::LimitsExceeded => f.write_str("image exceeds the decode memory limit"),
            Self::Empty => f.write_str("image has no pixels"),
            Self::InvalidTarget => f.write_str("resize target must be at least one pixel"),
            Self::Io { path, message, .. } => write!(f, "cannot read {}: {message}", path.display()),
        }
    }
}

impl std::error::Error for ImageError {}

impl ImageError {
    /// Converts an error from the `image` crate, decoding `format`.
    pub(crate) fn from_image(format: ImageFormat, error: &image::ImageError) -> Self {
        use image::ImageError as E;
        match error {
            E::Limits(_) => Self::LimitsExceeded,
            E::Unsupported(e) => Self::Unsupported {
                format: Some(format),
                message: e.to_string(),
            },
            E::Decoding(_) | E::Parameter(_) | E::Encoding(_) | E::IoError(_) => Self::Decode {
                format,
                message: error.to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_name_the_problem() {
        assert_eq!(
            ImageError::UnknownFormat.to_string(),
            "unknown or unsupported image format"
        );
        let e = ImageError::Decode {
            format: ImageFormat::Png,
            message: "bad crc".into(),
        };
        assert_eq!(e.to_string(), "malformed Png image: bad crc");
        let io = ImageError::Io {
            path: PathBuf::from("/x.png"),
            kind: std::io::ErrorKind::NotFound,
            message: "not found".into(),
        };
        assert_eq!(io.to_string(), "cannot read /x.png: not found");
    }
}
