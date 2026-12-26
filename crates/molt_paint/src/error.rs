//! Errors from building paint data.

use std::error::Error;
use std::fmt;

/// Why a paint value could not be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaintError {
    /// A gradient was given explicit stop offsets, but not one per color.
    StopCountMismatch {
        /// Number of colors.
        colors: usize,
        /// Number of stop offsets.
        stops: usize,
    },
    /// Image pixel data does not hold exactly `width * height` RGBA8 pixels.
    ImageDataLength {
        /// Bytes needed: `width * height * 4`, or `None` if that overflows.
        expected: Option<usize>,
        /// Bytes given.
        actual: usize,
    },
}

impl fmt::Display for PaintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StopCountMismatch { colors, stops } => {
                write!(f, "gradient has {colors} colors but {stops} stop offsets")
            }
            Self::ImageDataLength {
                expected: Some(expected),
                actual,
            } => write!(f, "image data is {actual} bytes, expected {expected}"),
            Self::ImageDataLength {
                expected: None,
                actual,
            } => {
                write!(f, "image data is {actual} bytes, but the image size overflows")
            }
        }
    }
}

impl Error for PaintError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages() {
        assert_eq!(
            PaintError::StopCountMismatch { colors: 2, stops: 3 }.to_string(),
            "gradient has 2 colors but 3 stop offsets"
        );
        assert_eq!(
            PaintError::ImageDataLength {
                expected: Some(16),
                actual: 3
            }
            .to_string(),
            "image data is 3 bytes, expected 16"
        );
        assert!(
            PaintError::ImageDataLength {
                expected: None,
                actual: 3
            }
            .to_string()
            .contains("overflows")
        );
    }
}
