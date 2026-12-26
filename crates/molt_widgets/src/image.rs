//! Images: [`Image`] (Flutter's `Image` with its `ImageProvider`s),
//! [`RawImage`] over [`RenderImage`], the owner's [`ImageCache`] and
//! [`precache_image`].
//!
//! # Loading
//!
//! An [`Image`] shows an [`ImageProvider`]: bytes in memory, a file, or an
//! already decoded [`molt_paint::Image`]. Encoded sources go through the
//! owner's image cache (`molt_image`'s [`ImageCache`] with its default limits,
//! [`BuildOwner::image_cache`]), keyed by the source and the requested
//! decode size ([`ImageKey`]), so every image showing the same source at the
//! same `cache_width` and `cache_height` shares one decode.
//!
//! A cache miss decodes on the UI thread when the source is in memory and
//! small (decoded at most [`SYNC_DECODE_MAX_BYTES`]), so the first frame
//! already shows it, as Flutter's synchronous memory images do. Files and
//! large images decode on the owner's worker thread
//! ([`BuildOwner::spawn_async`]); until the result arrives the image lays
//! out as an empty box of its given size (its `width` and `height`, or the
//! smallest size the constraints allow). Several images waiting for the
//! same key share one decode.
//!
//! A failed load shows the `error_builder`'s widget, or the empty box.
//! Failures are not cached: a new widget with the same source tries again.
//!
//! # Changing the source
//!
//! When the provider (or the decode size) changes, the image resolves the
//! new key. With `gapless_playback` the old image stays on screen until the
//! new one is ready (Flutter's `gaplessPlayback`); without it the image goes
//! blank meanwhile.
//!
//! # Animation
//!
//! Animated images (GIF, animated WebP and PNG) play with a ticker: frame
//! `i` shows from the sum of the delays before it, measured from the first
//! tick after the image arrived. A finite loop count plays the animation
//! `loop count + 1` times ([`LoopCount`]) and stops on the last frame. Delays
//! are used as stored (no clamping of 0 or 10 ms GIF delays); an animation
//! whose delays are all zero shows its first frame.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use molt_core::{Alignment, AlignmentDirectional, BoxFit, Color, Rect};
use molt_image::{DecodedImage, ImageCache, ImageError, ImageSource, LoopCount};
use molt_paint::{BlendMode, FilterQuality, ImageRepeat};
use molt_render::RenderImage;
use molt_semantics::SemanticsProperties;

use crate::context::{BuildCx, OwnerContext, StateHandle, owner_of_mut};
use crate::element::ElementId;
use crate::owner::BuildOwner;
use crate::semantics::{ExcludeSemantics, Semantics};
use crate::text::Directionality;
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, State, StatefulWidget, Widget};

/// The largest decoded size, in bytes (4 per pixel), a memory image is
/// decoded at on the UI thread. Larger ones go to the worker.
pub const SYNC_DECODE_MAX_BYTES: u64 = 1024 * 1024;

/// Where an [`Image`] comes from. Flutter's `ImageProvider`s.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageProvider {
    /// Encoded bytes or a file, decoded through the image cache.
    Source(ImageSource),
    /// An image already decoded (Flutter's `RawImage` input); not cached.
    Decoded(molt_paint::Image),
}

/// What the image cache is keyed by: the source and the size it is decoded
/// at. Flutter's `ResizeImage` key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageKey {
    /// The encoded source.
    pub source: ImageSource,
    /// The width to decode at, if resized.
    pub cache_width: Option<u32>,
    /// The height to decode at, if resized.
    pub cache_height: Option<u32>,
}

/// A load's outcome.
type LoadResult = Result<Arc<DecodedImage>, ImageError>;

/// The owner's image cache service.
#[derive(Default)]
struct ImageCacheService {
    cache: ImageCache<ImageKey>,
    /// Keys decoding on the worker, with the image elements waiting.
    pending: HashMap<ImageKey, Vec<ElementId>>,
    decodes: usize,
}

impl BuildOwner {
    fn image_service(&mut self) -> &mut ImageCacheService {
        if self.render.service::<ImageCacheService>().is_none() {
            self.render.insert_service(ImageCacheService::default());
        }
        self.render
            .service_mut::<ImageCacheService>()
            .unwrap_or_else(|| unreachable!("inserted above"))
    }

    /// The decoded image cache shared by every [`Image`]: `molt_image`'s
    /// [`ImageCache`], created with its default limits on first use. Change
    /// its limits or clear it here.
    pub fn image_cache(&mut self) -> &mut ImageCache<ImageKey> {
        &mut self.image_service().cache
    }

    /// How many decodes the image cache ran so far (UI thread and worker),
    /// for tests and diagnostics.
    pub fn image_decode_count(&self) -> usize {
        self.render
            .service::<ImageCacheService>()
            .map_or(0, |s| s.decodes)
    }
}

/// What resolving a key gave.
enum Resolved {
    Ready(LoadResult),
    Pending,
}

/// Whether `source` decodes on the UI thread.
fn decodes_synchronously(source: &ImageSource) -> bool {
    match source {
        ImageSource::Memory(bytes) => molt_image::peek_size(bytes).map_or(true, |(w, h)| {
            u64::from(w) * u64::from(h) * 4 <= SYNC_DECODE_MAX_BYTES
        }),
        ImageSource::File(_) => false,
    }
}

/// Looks `key` up in the cache, decoding it now or on the worker on a miss.
/// `listener` is told about a worker result.
fn resolve(owner: &mut BuildOwner, key: &ImageKey, listener: Option<ElementId>) -> Resolved {
    let service = owner.image_service();
    if let Some(hit) = service.cache.get(key) {
        return Resolved::Ready(Ok(hit));
    }
    if let Some(waiting) = service.pending.get_mut(key) {
        waiting.extend(listener);
        return Resolved::Pending;
    }
    if decodes_synchronously(&key.source) {
        service.decodes += 1;
        let result = key
            .source
            .load_resized(key.cache_width, key.cache_height)
            .map(Arc::new);
        if let Ok(decoded) = &result {
            service.cache.insert(key.clone(), Arc::clone(decoded));
        }
        return Resolved::Ready(result);
    }
    service
        .pending
        .insert(key.clone(), listener.into_iter().collect());
    let job_key = key.clone();
    let done_key = key.clone();
    owner.spawn_async(
        move || {
            job_key
                .source
                .load_resized(job_key.cache_width, job_key.cache_height)
                .map(Arc::new)
        },
        move |cx, result: LoadResult| finish(crate::context::owner_of_mut(cx), &done_key, &result),
    );
    Resolved::Pending
}

/// A worker decode finished: caches it and hands it to the waiting images.
fn finish(owner: &mut BuildOwner, key: &ImageKey, result: &LoadResult) {
    let service = owner.image_service();
    service.decodes += 1;
    if let Ok(decoded) = &result {
        service.cache.insert(key.clone(), Arc::clone(decoded));
    }
    let waiting = service.pending.remove(key).unwrap_or_default();
    for element in waiting {
        let delivered = owner
            .with_state_mut::<ImageState, _>(element, |s| {
                let wanted = s.key.as_ref() == Some(key);
                if wanted {
                    s.deliver(result.clone(), false);
                }
                wanted
            })
            .unwrap_or(false);
        if delivered {
            owner.mark_needs_build(element);
        }
    }
}

/// Loads `provider` into the image cache ahead of time, Flutter's
/// `precacheImage`: decoded now when small and in memory, else on the
/// worker (see [`WidgetTester::run_async`](crate::testing::WidgetTester::run_async)
/// in tests). An [`Image`] showing the same provider at the same decode
/// size then finds it in the cache. Decoded providers need no caching.
pub fn precache_image(
    cx: &mut impl OwnerContext,
    provider: &ImageProvider,
    cache_width: Option<u32>,
    cache_height: Option<u32>,
) {
    if let ImageProvider::Source(source) = provider {
        let key = ImageKey {
            source: source.clone(),
            cache_width,
            cache_height,
        };
        let _ = resolve(owner_of_mut(cx), &key, None);
    }
}

/// Builds what a failed image shows. Flutter's `ImageErrorWidgetBuilder`.
pub type ImageErrorBuilder = Rc<dyn Fn(&mut BuildCx<'_>, &ImageError) -> Widget>;

/// Wraps the image as frames arrive, Flutter's `ImageFrameBuilder`: the
/// image widget, the number of the frame shown (`None` before the first),
/// and whether the image was ready when first built.
pub type ImageFrameBuilder = Rc<dyn Fn(&mut BuildCx<'_>, Widget, Option<usize>, bool) -> Widget>;

/// Shows an image from an [`ImageProvider`]. Flutter's `Image`. See the
/// [module docs](crate::image) for loading, caching and animation.
#[derive(Clone)]
pub struct Image {
    provider: ImageProvider,
    raw: RawImage,
    alignment_directional: Option<AlignmentDirectional>,
    cache_width: Option<u32>,
    cache_height: Option<u32>,
    semantic_label: Option<String>,
    exclude_from_semantics: bool,
    error_builder: Option<ImageErrorBuilder>,
    frame_builder: Option<ImageFrameBuilder>,
    gapless_playback: bool,
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Image")
            .field("width", &self.raw.config.width)
            .field("height", &self.raw.config.height)
            .field("cache_width", &self.cache_width)
            .field("cache_height", &self.cache_height)
            .field("semantic_label", &self.semantic_label)
            .finish_non_exhaustive()
    }
}

macro_rules! raw_setters {
    ($($(#[$doc:meta])* $name:ident: $ty:ty => $field:ident $(($wrap:path))?,)*) => {
        $(
            $(#[$doc])*
            pub fn $name(mut self, value: $ty) -> Self {
                self.raw.config.$field = $($wrap)?(value);
                self
            }
        )*
    };
}

impl Image {
    /// An image from `provider`.
    pub fn new(provider: ImageProvider) -> Self {
        Self {
            provider,
            raw: RawImage::new(None),
            alignment_directional: None,
            cache_width: None,
            cache_height: None,
            semantic_label: None,
            exclude_from_semantics: false,
            error_builder: None,
            frame_builder: None,
            gapless_playback: false,
        }
    }

    /// An image decoded from encoded bytes in memory. Flutter's
    /// `Image.memory`.
    pub fn memory(bytes: impl Into<Arc<[u8]>>) -> Self {
        Self::new(ImageProvider::Source(ImageSource::Memory(bytes.into())))
    }

    /// An image read from a file and decoded on the worker. Flutter's
    /// `Image.file`.
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::new(ImageProvider::Source(ImageSource::File(path.into())))
    }

    /// An image already decoded.
    pub fn from_image(image: molt_paint::Image) -> Self {
        Self::new(ImageProvider::Decoded(image))
    }

    raw_setters! {
        /// A fixed width.
        width: f64 => width(Some),
        /// A fixed height.
        height: f64 => height(Some),
        /// Image pixels per logical pixel. Default 1.
        scale: f64 => scale,
        /// How the image fits its box.
        fit: BoxFit => fit(Some),
        /// Where the image goes in its box. Default centered.
        alignment: Alignment => alignment,
        /// How the rest of the box is painted.
        repeat: ImageRepeat => repeat,
        /// The stretchable middle of a nine-patch image.
        center_slice: Rect => center_slice(Some),
        /// A color blended onto the image with `color_blend_mode`.
        color: Color => color(Some),
        /// How `color` blends. Default [`BlendMode::SrcIn`].
        color_blend_mode: BlendMode => color_blend_mode(Some),
        /// Opacity, `0.0..=1.0`.
        opacity: f32 => opacity,
        /// How the image is sampled when scaled. Default medium.
        filter_quality: FilterQuality => filter_quality,
        /// Whether to mirror the image in right-to-left text.
        match_text_direction: bool => match_text_direction,
        /// Whether image edges are anti-aliased.
        is_anti_alias: bool => is_anti_alias,
    }

    /// Where the image goes, resolved with the ambient [`Directionality`].
    /// Wins over [`alignment`](Self::alignment).
    pub fn alignment_directional(mut self, alignment: AlignmentDirectional) -> Self {
        self.alignment_directional = Some(alignment);
        self
    }

    /// Decodes at this width (the height follows the aspect ratio unless
    /// given too). Flutter's `cacheWidth`.
    pub fn cache_width(mut self, width: u32) -> Self {
        self.cache_width = Some(width);
        self
    }

    /// Decodes at this height. Flutter's `cacheHeight`.
    pub fn cache_height(mut self, height: u32) -> Self {
        self.cache_height = Some(height);
        self
    }

    /// The label screen readers read.
    pub fn semantic_label(mut self, label: impl Into<String>) -> Self {
        self.semantic_label = Some(label.into());
        self
    }

    /// Whether the image is left out of the semantics tree.
    pub fn exclude_from_semantics(mut self, exclude: bool) -> Self {
        self.exclude_from_semantics = exclude;
        self
    }

    /// What to show when loading fails.
    pub fn error_builder(mut self, f: impl Fn(&mut BuildCx<'_>, &ImageError) -> Widget + 'static) -> Self {
        self.error_builder = Some(Rc::new(f));
        self
    }

    /// Wraps the image as frames arrive.
    pub fn frame_builder(
        mut self,
        f: impl Fn(&mut BuildCx<'_>, Widget, Option<usize>, bool) -> Widget + 'static,
    ) -> Self {
        self.frame_builder = Some(Rc::new(f));
        self
    }

    /// Whether the old image stays until a new source is ready.
    pub fn gapless_playback(mut self, gapless: bool) -> Self {
        self.gapless_playback = gapless;
        self
    }

    /// The provider.
    pub fn provider(&self) -> &ImageProvider {
        &self.provider
    }

    fn key(&self) -> Option<ImageKey> {
        match &self.provider {
            ImageProvider::Source(source) => Some(ImageKey {
                source: source.clone(),
                cache_width: self.cache_width,
                cache_height: self.cache_height,
            }),
            ImageProvider::Decoded(_) => None,
        }
    }
}

/// The state of an [`Image`].
#[derive(Debug, Default)]
pub struct ImageState {
    /// The key resolved, `None` for a decoded provider.
    key: Option<ImageKey>,
    /// Whether a key was resolved at all.
    resolved: bool,
    /// The last load's outcome (kept across a source change with gapless
    /// playback).
    result: Option<LoadResult>,
    /// The frame shown.
    frame: usize,
    /// Frames shown since the image arrived, for the frame builder.
    frame_number: Option<usize>,
    /// Whether the image was ready on its first build.
    synchronous: bool,
    /// Whether the animation of the current result needs (re)starting.
    restart_animation: bool,
}

impl ImageState {
    /// Takes a load's outcome.
    fn deliver(&mut self, result: LoadResult, synchronous: bool) {
        self.result = Some(result);
        self.frame = 0;
        self.frame_number = Some(0);
        self.synchronous = synchronous;
        self.restart_animation = true;
    }

    /// The decoded image of the current result.
    fn decoded(&self) -> Option<&Arc<DecodedImage>> {
        self.result.as_ref().and_then(|r| r.as_ref().ok())
    }

    /// The frame shown (0 for still images and before loading).
    pub fn frame(&self) -> usize {
        self.frame
    }

    fn resolve(&mut self, widget: &Image, cx: &mut BuildCx<'_>) {
        let key = widget.key();
        if self.resolved && key == self.key {
            return;
        }
        self.resolved = true;
        self.key.clone_from(&key);
        if !widget.gapless_playback || self.result.as_ref().is_some_and(Result::is_err) {
            self.result = None;
            self.frame_number = None;
        }
        cx.stop_ticker();
        let Some(key) = key else {
            self.result = None;
            self.frame_number = Some(0);
            self.synchronous = true;
            return;
        };
        let element = cx.element();
        match resolve(owner_of_mut(cx), &key, Some(element)) {
            Resolved::Ready(result) => self.deliver(result, true),
            Resolved::Pending => self.synchronous = false,
        }
    }
}

/// Which frame of `image` shows `elapsed` after the animation started, and
/// whether the animation is over.
pub(crate) fn frame_at(image: &DecodedImage, elapsed: Duration) -> (usize, bool) {
    let count = image.frames.len();
    let total: Duration = image.frames.iter().map(|f| f.delay).sum();
    if count <= 1 || total.is_zero() {
        return (0, true);
    }
    let total = total.as_nanos();
    let t = elapsed.as_nanos();
    if let LoopCount::Finite(repeats) = image.loop_count
        && t / total > u128::from(repeats)
    {
        return (count - 1, true);
    }
    let mut rest = t % total;
    for (i, frame) in image.frames.iter().enumerate() {
        let delay = frame.delay.as_nanos();
        if rest < delay {
            return (i, false);
        }
        rest -= delay;
    }
    (count - 1, false)
}

impl StatefulWidget for Image {
    type State = ImageState;

    fn create_state(&self) -> ImageState {
        ImageState::default()
    }
}

impl State<Image> for ImageState {
    fn on_tick(&mut self, _widget: &Image, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let Some(decoded) = self.decoded() else {
            cx.stop_ticker();
            return;
        };
        let (frame, done) = frame_at(decoded, elapsed);
        if frame != self.frame {
            self.frame = frame;
            self.frame_number = Some(self.frame_number.map_or(0, |n| n + 1));
            cx.mark_needs_build();
        }
        if done {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &Image, cx: &mut BuildCx<'_>) -> Widget {
        self.resolve(widget, cx);
        if self.restart_animation {
            self.restart_animation = false;
            cx.stop_ticker();
            if self.decoded().is_some_and(|d| d.is_animated()) {
                cx.start_ticker();
            }
        }
        if let Some(Err(error)) = &self.result
            && let Some(builder) = &widget.error_builder
        {
            let error = error.clone();
            return builder(cx, &error);
        }
        let image = match &widget.provider {
            ImageProvider::Decoded(image) => Some(image.clone()),
            ImageProvider::Source(_) => self
                .decoded()
                .and_then(|d| d.frames.get(self.frame).or(d.frames.first()))
                .map(|f| f.image.clone()),
        };
        let mut raw = widget.raw.clone();
        raw.config.image = image;
        if let Some(alignment) = widget.alignment_directional {
            raw.config.alignment = alignment.resolve(Directionality::of(cx));
        }
        let mut child = raw.into_widget();
        if let Some(builder) = &widget.frame_builder {
            child = builder(cx, child, self.frame_number, self.synchronous);
        }
        if widget.exclude_from_semantics {
            return ExcludeSemantics::new(child).into_widget();
        }
        match &widget.semantic_label {
            Some(label) => Semantics::new(
                SemanticsProperties {
                    label: Some(label.clone()),
                    ..SemanticsProperties::default()
                },
                child,
            )
            .container(true)
            .into_widget(),
            None => child,
        }
    }
}

impl StateHandle<ImageState> {
    /// The frame an [`Image`] shows (0 for still images).
    pub fn frame(&self, cx: &impl OwnerContext) -> Option<usize> {
        self.read(cx, ImageState::frame)
    }
}

/// Paints a decoded image with a [`RenderImage`]. Flutter's `RawImage`.
///
/// The text direction for `match_text_direction` comes from the ambient
/// [`Directionality`]; the alignment is used as given (already resolved).
#[derive(Clone, Debug, PartialEq)]
pub struct RawImage {
    config: RenderImage,
}

impl RawImage {
    /// Shows `image` (nothing when `None`) with Flutter's defaults.
    pub fn new(image: Option<molt_paint::Image>) -> Self {
        Self {
            config: RenderImage::new(image),
        }
    }

    /// Sets every field from `config` (its text direction is replaced by
    /// the ambient one).
    pub fn from_render(config: RenderImage) -> Self {
        Self { config }
    }

    /// The render object fields this widget sets.
    pub fn config(&self) -> &RenderImage {
        &self.config
    }

    /// The fields with the ambient text direction.
    fn resolved(&self, cx: &mut BuildCx<'_>) -> RenderImage {
        let mut config = self.config.clone();
        if config.match_text_direction {
            config.text_direction = Some(Directionality::of(cx));
        }
        config
    }
}

impl RenderObjectWidget for RawImage {
    type Render = RenderImage;

    fn create_render_object(&self, cx: &mut BuildCx<'_>) -> RenderImage {
        self.resolved(cx)
    }

    fn update_render_object(&self, cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderImage>) {
        let new = self.resolved(cx);
        let dims = |r: &RenderImage| r.image.as_ref().map(|i| (i.width(), i.height()));
        let relayout = |r: &RenderImage| {
            r.width != new.width
                || r.height != new.height
                || r.scale != new.scale
                || (dims(r) != dims(&new) && (new.width.is_none() || new.height.is_none()))
        };
        if !render.layout_if(relayout, |r| *r = new.clone()) {
            render.paint_if(|r| *r != new, |r| *r = new.clone());
        }
    }

    fn children(&self) -> Children<'_> {
        Children::None
    }
}
