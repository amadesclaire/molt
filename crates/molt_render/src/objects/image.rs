//! [`RenderImage`].

use molt_core::{Alignment, BoxConstraints, BoxFit, Color, Offset, Rect, Size, TextDirection};
use molt_paint::{BlendMode, ColorFilter, FilterQuality, Image, ImagePaintOptions, ImageRepeat, paint_image};
use molt_semantics::{SemanticsConfiguration, SemanticsFlag};

use crate::intrinsics::IntrinsicCtx;
use crate::layout::LayoutCtx;
use crate::object::RenderObject;
use crate::paint::PaintCtx;
use crate::tree::Dirty;

/// Paints an [`Image`], like Flutter's `RenderImage` (behind `RawImage`).
///
/// # Size
///
/// Flutter's `_sizeForConstraints`: `width` and `height`, where given,
/// tighten the incoming constraints (as far as they allow). Without an
/// image the box takes the smallest size those constraints allow.
/// Otherwise it takes the image's size divided by `scale`, adjusted by
/// [`BoxConstraints::constrain_size_and_attempt_to_preserve_aspect_ratio`]:
/// as close to that size as the constraints allow, keeping the image's
/// aspect ratio where it can. Intrinsics and dry layout use the same rule.
///
/// # Paint
///
/// The image is painted with [`paint_image`] into the whole box, with
/// `fit`, `alignment`, `repeat`, `center_slice`, `scale`, `opacity`,
/// `filter_quality` and `is_anti_alias`. A `color` tints it through
/// [`ColorFilter::mode`] with `color_blend_mode`, [`BlendMode::SrcIn`] by
/// default as in Flutter. With `match_text_direction` and a right-to-left
/// `text_direction` the image is mirrored. `alignment` is already
/// resolved: the widget layer resolves an `AlignmentDirectional` with the
/// text direction before handing it over.
///
/// # Updates
///
/// Use [`set_image`](Self::set_image) with
/// [`RenderTree::update_with`](crate::RenderTree::update_with): a new image
/// of the same size repaints without relayout, as in Flutter. `width`,
/// `height` and `scale` change layout; the other fields only change paint
/// and can go through
/// [`update_paint_only`](crate::RenderTree::update_paint_only).
///
/// # Hit testing and semantics
///
/// Opaque to hit testing anywhere inside it. It marks its semantics with
/// [`SemanticsFlag::IsImage`] and says nothing else: the widget layer puts
/// a `RenderSemanticsAnnotations` with the label above it, which absorbs
/// the flag into the labelled node. That parent should not set `image`
/// itself, or the two flags clash and the image gets a node of its own.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct RenderImage {
    /// The image to paint, if loaded.
    pub image: Option<Image>,
    /// A fixed width, if any.
    pub width: Option<f64>,
    /// A fixed height, if any.
    pub height: Option<f64>,
    /// Image pixels per logical pixel.
    pub scale: f64,
    /// A color to tint the image with.
    pub color: Option<Color>,
    /// How `color` is blended. `None` means [`BlendMode::SrcIn`].
    pub color_blend_mode: Option<BlendMode>,
    /// Opacity, `0.0..=1.0`.
    pub opacity: f32,
    /// How the image is sampled when scaled.
    pub filter_quality: FilterQuality,
    /// How the image is fitted into the box. `None` is [`paint_image`]'s
    /// default: scale down, or fill with a center slice.
    pub fit: Option<BoxFit>,
    /// Where the image goes in the box, resolved for the text direction.
    pub alignment: Alignment,
    /// How the rest of the box is painted.
    pub repeat: ImageRepeat,
    /// The stretchable middle of a nine-patch image.
    pub center_slice: Option<Rect>,
    /// Whether to mirror the image in right-to-left text.
    pub match_text_direction: bool,
    /// The ambient text direction, for `match_text_direction`.
    pub text_direction: Option<TextDirection>,
    /// Whether to invert the image's colors. Recorded for fidelity with
    /// Flutter but not painted yet: molt's paint has no color inversion.
    pub invert_colors: bool,
    /// Whether image edges are anti-aliased.
    pub is_anti_alias: bool,
}

impl RenderImage {
    /// A render image with Flutter's defaults: scale 1, opaque, medium
    /// filter quality, no fit, centered, no repeat.
    pub const fn new(image: Option<Image>) -> Self {
        Self {
            image,
            width: None,
            height: None,
            scale: 1.0,
            color: None,
            color_blend_mode: None,
            opacity: 1.0,
            filter_quality: FilterQuality::Medium,
            fit: None,
            alignment: Alignment::CENTER,
            repeat: ImageRepeat::NoRepeat,
            center_slice: None,
            match_text_direction: false,
            text_direction: None,
            invert_colors: false,
            is_anti_alias: false,
        }
    }

    /// Replaces the image and says what needs updating, Flutter's
    /// `RenderImage.image` setter: nothing for the same image, layout when
    /// the size changed and `width` or `height` is free, otherwise paint.
    pub fn set_image(&mut self, image: Option<Image>) -> Dirty {
        if image == self.image {
            return Dirty::None;
        }
        let dims = |i: &Option<Image>| i.as_ref().map(|i| (i.width(), i.height()));
        let size_changed = dims(&image) != dims(&self.image);
        self.image = image;
        if size_changed && (self.width.is_none() || self.height.is_none()) {
            Dirty::Layout
        } else {
            Dirty::Paint
        }
    }

    /// Flutter's `_sizeForConstraints`.
    pub fn size_for_constraints(&self, constraints: BoxConstraints) -> Size {
        let constraints = BoxConstraints::tight_for(self.width, self.height).enforce(constraints);
        let Some(image) = &self.image else {
            return constraints.smallest();
        };
        let scale = self.effective_scale();
        constraints.constrain_size_and_attempt_to_preserve_aspect_ratio(Size::new(
            f64::from(image.width()) / scale,
            f64::from(image.height()) / scale,
        ))
    }

    fn effective_scale(&self) -> f64 {
        if self.scale > 0.0 && self.scale.is_finite() {
            self.scale
        } else {
            1.0
        }
    }

    /// Whether the image is painted mirrored.
    fn flip_horizontally(&self) -> bool {
        self.match_text_direction && self.text_direction == Some(TextDirection::Rtl)
    }

    /// The [`paint_image`] options this object paints with.
    pub fn paint_options(&self) -> ImagePaintOptions {
        ImagePaintOptions {
            fit: self.fit,
            alignment: self.alignment,
            repeat: self.repeat,
            center_slice: self.center_slice,
            scale: self.effective_scale(),
            flip_horizontally: self.flip_horizontally(),
            opacity: self.opacity,
            filter_quality: self.filter_quality,
            color_filter: self
                .color
                .map(|color| ColorFilter::mode(color, self.color_blend_mode.unwrap_or(BlendMode::SrcIn))),
            blend_mode: BlendMode::SrcOver,
            anti_alias: self.is_anti_alias,
        }
    }

    fn has_fixed_size(&self) -> bool {
        self.width.is_some() || self.height.is_some()
    }
}

impl Default for RenderImage {
    fn default() -> Self {
        Self::new(None)
    }
}

/// Flutter's `BoxConstraints.tightForFinite`: tight along each finite
/// dimension, unconstrained along an infinite one.
fn tight_for_finite(width: f64, height: f64) -> BoxConstraints {
    BoxConstraints::tight_for(
        width.is_finite().then_some(width),
        height.is_finite().then_some(height),
    )
}

impl RenderObject for RenderImage {
    fn perform_layout(&mut self, _ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        self.size_for_constraints(constraints)
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let Some(image) = &self.image else {
            return;
        };
        let rect = Rect::from_origin_size(offset, ctx.size());
        paint_image(ctx.canvas(), rect, image, &self.paint_options());
    }

    fn hit_test_self(&self, _position: Offset) -> bool {
        true
    }

    fn compute_min_intrinsic_width(&self, _ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        if !self.has_fixed_size() {
            return 0.0;
        }
        self.size_for_constraints(tight_for_finite(f64::INFINITY, height))
            .width
    }

    fn compute_max_intrinsic_width(&self, _ctx: &mut IntrinsicCtx<'_>, height: f64) -> f64 {
        self.size_for_constraints(tight_for_finite(f64::INFINITY, height))
            .width
    }

    fn compute_min_intrinsic_height(&self, _ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        if !self.has_fixed_size() {
            return 0.0;
        }
        self.size_for_constraints(tight_for_finite(width, f64::INFINITY))
            .height
    }

    fn compute_max_intrinsic_height(&self, _ctx: &mut IntrinsicCtx<'_>, width: f64) -> f64 {
        self.size_for_constraints(tight_for_finite(width, f64::INFINITY))
            .height
    }

    fn compute_dry_layout(&self, _ctx: &mut IntrinsicCtx<'_>, constraints: BoxConstraints) -> Size {
        self.size_for_constraints(constraints)
    }

    fn describe_semantics_configuration(&self, config: &mut SemanticsConfiguration) {
        config.flags.insert(SemanticsFlag::IsImage);
    }
}

#[cfg(test)]
mod tests;
