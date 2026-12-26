//! How a box of one size is fitted into a box of another size.

use crate::Size;

/// How to fit content of one size into a box of another size.
///
/// Mirrors Flutter's `BoxFit`. See [`apply_box_fit`] for the exact sizes
/// each mode produces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BoxFit {
    /// Fill the box, distorting the content's aspect ratio.
    Fill,
    /// As large as possible while still fitting entirely in the box.
    Contain,
    /// As small as possible while still covering the whole box. Content may be
    /// cut off.
    Cover,
    /// Match the box's width. Content may be cut off or leave space above and
    /// below.
    FitWidth,
    /// Match the box's height. Content may be cut off or leave space to the
    /// sides.
    FitHeight,
    /// No scaling. The content is cut down to the box if it is larger.
    None,
    /// Like [`None`](Self::None) when the content fits, otherwise like
    /// [`Contain`](Self::Contain).
    ScaleDown,
}

/// The result of [`apply_box_fit`].
///
/// Mirrors Flutter's `FittedSizes`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FittedSizes {
    /// The part of the input to show, as a size in input units.
    pub source: Size,
    /// The size to draw that part at, in output units.
    pub destination: Size,
}

/// Works out how much of `input` to show and how large to draw it in a box of
/// `output`, according to `fit`.
///
/// A faithful port of Flutter's `applyBoxFit`. Where to put the two sizes
/// (usually centered) is up to the caller, typically with
/// [`Alignment::inscribe`](crate::Alignment::inscribe). When either size has a
/// zero or negative dimension, both results are [`Size::ZERO`].
pub fn apply_box_fit(fit: BoxFit, input: Size, output: Size) -> FittedSizes {
    if input.height <= 0.0 || input.width <= 0.0 || output.height <= 0.0 || output.width <= 0.0 {
        return FittedSizes::default();
    }

    // Whether the output box is wider, relative to its height, than the input.
    let output_is_wider = output.width / output.height > input.width / input.height;
    // Input scaled so its height matches the output height.
    let contain_by_height = || Size::new(input.width * output.height / input.height, output.height);
    // Input scaled so its width matches the output width.
    let contain_by_width = || Size::new(output.width, input.height * output.width / input.width);
    // The part of the input with the output's aspect ratio and the input's width.
    let cover_by_width = || Size::new(input.width, input.width * output.height / output.width);
    // The part of the input with the output's aspect ratio and the input's height.
    let cover_by_height = || Size::new(input.height * output.width / output.height, input.height);

    let (source, destination) = match fit {
        BoxFit::Fill => (input, output),
        BoxFit::Contain => {
            if output_is_wider {
                (input, contain_by_height())
            } else {
                (input, contain_by_width())
            }
        }
        BoxFit::Cover => {
            if output_is_wider {
                (cover_by_width(), output)
            } else {
                (cover_by_height(), output)
            }
        }
        BoxFit::FitWidth => {
            if output_is_wider {
                (cover_by_width(), output)
            } else {
                (input, contain_by_width())
            }
        }
        BoxFit::FitHeight => {
            if output_is_wider {
                (input, contain_by_height())
            } else {
                (cover_by_height(), output)
            }
        }
        BoxFit::None => {
            let source = Size::new(input.width.min(output.width), input.height.min(output.height));
            (source, source)
        }
        BoxFit::ScaleDown => {
            let mut destination = input;
            let aspect_ratio = input.width / input.height;
            if destination.height > output.height {
                destination = Size::new(output.height * aspect_ratio, output.height);
            }
            if destination.width > output.width {
                destination = Size::new(output.width, output.width / aspect_ratio);
            }
            (input, destination)
        }
    };
    FittedSizes { source, destination }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fit(fit: BoxFit, input: (f64, f64), output: (f64, f64)) -> (Size, Size) {
        let r = apply_box_fit(fit, Size::new(input.0, input.1), Size::new(output.0, output.1));
        (r.source, r.destination)
    }

    fn s(w: f64, h: f64) -> Size {
        Size::new(w, h)
    }

    // Expected values below were worked out by hand from Flutter's applyBoxFit.
    // "wide" is a 200x100 input in a 100x100 box (output narrower than input).
    // "tall" is a 100x200 input in a 100x100 box (output wider than input).

    #[test]
    fn fill() {
        assert_eq!(
            fit(BoxFit::Fill, (200.0, 100.0), (100.0, 100.0)),
            (s(200.0, 100.0), s(100.0, 100.0))
        );
    }

    #[test]
    fn contain() {
        assert_eq!(
            fit(BoxFit::Contain, (200.0, 100.0), (100.0, 100.0)),
            (s(200.0, 100.0), s(100.0, 50.0))
        );
        assert_eq!(
            fit(BoxFit::Contain, (100.0, 200.0), (100.0, 100.0)),
            (s(100.0, 200.0), s(50.0, 100.0))
        );
        // Contain scales up too.
        assert_eq!(
            fit(BoxFit::Contain, (10.0, 20.0), (100.0, 100.0)),
            (s(10.0, 20.0), s(50.0, 100.0))
        );
    }

    #[test]
    fn cover() {
        assert_eq!(
            fit(BoxFit::Cover, (200.0, 100.0), (100.0, 100.0)),
            (s(100.0, 100.0), s(100.0, 100.0))
        );
        assert_eq!(
            fit(BoxFit::Cover, (100.0, 200.0), (100.0, 100.0)),
            (s(100.0, 100.0), s(100.0, 100.0))
        );
        assert_eq!(
            fit(BoxFit::Cover, (300.0, 100.0), (200.0, 100.0)),
            (s(200.0, 100.0), s(200.0, 100.0))
        );
        assert_eq!(
            fit(BoxFit::Cover, (100.0, 300.0), (200.0, 100.0)),
            (s(100.0, 50.0), s(200.0, 100.0))
        );
    }

    #[test]
    fn fit_width() {
        // Output narrower than input: like contain.
        assert_eq!(
            fit(BoxFit::FitWidth, (200.0, 100.0), (100.0, 100.0)),
            (s(200.0, 100.0), s(100.0, 50.0))
        );
        // Output wider than input: like cover.
        assert_eq!(
            fit(BoxFit::FitWidth, (100.0, 200.0), (100.0, 100.0)),
            (s(100.0, 100.0), s(100.0, 100.0))
        );
    }

    #[test]
    fn fit_height() {
        // Output narrower than input: like cover.
        assert_eq!(
            fit(BoxFit::FitHeight, (200.0, 100.0), (100.0, 100.0)),
            (s(100.0, 100.0), s(100.0, 100.0))
        );
        // Output wider than input: like contain.
        assert_eq!(
            fit(BoxFit::FitHeight, (100.0, 200.0), (100.0, 100.0)),
            (s(100.0, 200.0), s(50.0, 100.0))
        );
    }

    #[test]
    fn none() {
        assert_eq!(
            fit(BoxFit::None, (200.0, 50.0), (100.0, 100.0)),
            (s(100.0, 50.0), s(100.0, 50.0))
        );
        assert_eq!(
            fit(BoxFit::None, (20.0, 30.0), (100.0, 100.0)),
            (s(20.0, 30.0), s(20.0, 30.0))
        );
    }

    #[test]
    fn scale_down() {
        // Fits already: unchanged.
        assert_eq!(
            fit(BoxFit::ScaleDown, (20.0, 30.0), (100.0, 100.0)),
            (s(20.0, 30.0), s(20.0, 30.0))
        );
        // Too wide: shrinks like contain.
        assert_eq!(
            fit(BoxFit::ScaleDown, (200.0, 100.0), (100.0, 100.0)),
            (s(200.0, 100.0), s(100.0, 50.0))
        );
        // Too tall: shrinks like contain.
        assert_eq!(
            fit(BoxFit::ScaleDown, (100.0, 400.0), (100.0, 100.0)),
            (s(100.0, 400.0), s(25.0, 100.0))
        );
        // Too tall and, after the height step, still too wide.
        assert_eq!(
            fit(BoxFit::ScaleDown, (400.0, 200.0), (100.0, 100.0)),
            (s(400.0, 200.0), s(100.0, 50.0))
        );
    }

    #[test]
    fn empty_sizes_give_zero() {
        let zero = (Size::ZERO, Size::ZERO);
        assert_eq!(fit(BoxFit::Fill, (0.0, 10.0), (10.0, 10.0)), zero);
        assert_eq!(fit(BoxFit::Contain, (10.0, 10.0), (10.0, -1.0)), zero);
    }
}
