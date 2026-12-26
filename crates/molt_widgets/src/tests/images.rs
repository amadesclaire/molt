//! `Image`, `RawImage`, the owner's image cache, worker decodes, GIF
//! playback and decoration images.

use std::borrow::Cow;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use ::image::codecs::png::PngEncoder;
use ::image::{ExtendedColorType, ImageEncoder};
use molt_core::{Alignment, AlignmentDirectional, BoxFit, Rect, Size, TextDirection};
use molt_paint::{BoxDecoration, DecorationImage, DisplayList, DrawOp};
use molt_semantics::SemanticsFlag;

use super::find_one;
use crate::testing::WidgetTester;
use crate::{
    Align, Container, Directionality, Image, ImageProvider, ImageState, IntoWidget, Key, SizedBox,
    StateHandle, Widget, precache_image,
};

/// A `width` x `height` PNG, every pixel `rgba`.
fn png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let data: Vec<u8> = (0..width * height).flat_map(|_| rgba).collect();
    let mut out = Vec::new();
    PngEncoder::new(&mut out)
        .write_image(&data, width, height, ExtendedColorType::Rgba8)
        .unwrap();
    out
}

/// A 4 x 4 GIF of three full frames (red, green, blue) showing 100, 200
/// and 300 ms, repeated `repeats` times after the first play.
fn three_frame_gif(repeats: u16) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let palette = [255, 0, 0, 0, 255, 0, 0, 0, 255];
        let mut encoder = ::gif::Encoder::new(&mut out, 4, 4, &palette).unwrap();
        encoder.set_repeat(::gif::Repeat::Finite(repeats)).unwrap();
        for (index, delay) in [(0u8, 10u16), (1, 20), (2, 30)] {
            let frame = ::gif::Frame {
                width: 4,
                height: 4,
                delay,
                buffer: Cow::Owned(vec![index; 16]),
                ..::gif::Frame::default()
            };
            encoder.write_frame(&frame).unwrap();
        }
    }
    out
}

fn top_left<M>(child: impl IntoWidget<M>) -> Widget {
    Align::new(Alignment::TOP_LEFT).child(child).into_widget()
}

/// Every op, embedded display lists flattened.
fn ops(list: &DisplayList) -> Vec<DrawOp> {
    let mut out = Vec::new();
    for op in list.ops() {
        match op {
            DrawOp::DrawDisplayList(inner) => out.extend(ops(inner)),
            other => out.push(other.clone()),
        }
    }
    out
}

/// The destination rects and image sizes of every image drawn.
fn drawn_images(t: &WidgetTester) -> Vec<(Rect, (u32, u32))> {
    ops(&t.display_list().unwrap())
        .into_iter()
        .filter_map(|op| match op {
            DrawOp::DrawImageRect { image, dst, .. } => Some((dst, (image.width(), image.height()))),
            _ => None,
        })
        .collect()
}

fn image_size(t: &WidgetTester) -> Size {
    t.size(find_one::<Image>(t)).unwrap()
}

#[test]
fn image_sizes_from_its_pixels_or_its_given_size() {
    let bytes = png(20, 10, [255, 0, 0, 255]);
    let mut t = WidgetTester::new();
    t.pump_widget(top_left(Image::memory(bytes.clone()))).unwrap();
    assert_eq!(image_size(&t), Size::new(20.0, 10.0));
    assert_eq!(
        drawn_images(&t),
        [(Rect::from_ltwh(0.0, 0.0, 20.0, 10.0), (20, 10))]
    );
    // A width alone keeps the aspect ratio.
    t.pump_widget(top_left(Image::memory(bytes.clone()).width(40.0)))
        .unwrap();
    assert_eq!(image_size(&t), Size::new(40.0, 20.0));
    // Both given: exactly that box.
    t.pump_widget(top_left(Image::memory(bytes.clone()).width(40.0).height(15.0)))
        .unwrap();
    assert_eq!(image_size(&t), Size::new(40.0, 15.0));
    // A scale of 2 halves the natural size.
    t.pump_widget(top_left(Image::memory(bytes).scale(2.0))).unwrap();
    assert_eq!(image_size(&t), Size::new(10.0, 5.0));
}

#[test]
fn fit_and_alignment_reach_the_display_list() {
    let bytes = png(20, 10, [0, 0, 255, 255]);
    let mut t = WidgetTester::new();
    let boxed = |image: Image| top_left(image.width(100.0).height(100.0));
    t.pump_widget(boxed(
        Image::memory(bytes.clone())
            .fit(BoxFit::Contain)
            .alignment(Alignment::TOP_LEFT),
    ))
    .unwrap();
    assert_eq!(drawn_images(&t)[0].0, Rect::from_ltwh(0.0, 0.0, 100.0, 50.0));
    t.pump_widget(boxed(
        Image::memory(bytes.clone())
            .fit(BoxFit::Contain)
            .alignment(Alignment::BOTTOM_RIGHT),
    ))
    .unwrap();
    assert_eq!(drawn_images(&t)[0].0, Rect::from_ltwh(0.0, 50.0, 100.0, 50.0));
    // Directional alignment follows the ambient direction.
    let directional = |direction| {
        Directionality::new(
            direction,
            boxed(
                Image::memory(bytes.clone())
                    .fit(BoxFit::None)
                    .alignment_directional(AlignmentDirectional::TOP_START),
            ),
        )
    };
    t.pump_widget(directional(TextDirection::Rtl)).unwrap();
    assert_eq!(drawn_images(&t)[0].0, Rect::from_ltwh(80.0, 0.0, 20.0, 10.0));
    t.pump_widget(directional(TextDirection::Ltr)).unwrap();
    assert_eq!(drawn_images(&t)[0].0, Rect::from_ltwh(0.0, 0.0, 20.0, 10.0));
}

#[test]
fn the_cache_decodes_each_source_and_size_once() {
    let bytes = png(8, 8, [0, 255, 0, 255]);
    let mut t = WidgetTester::new();
    let two = |cache_width: Option<u32>| {
        let image = |b: Vec<u8>| match cache_width {
            Some(w) => Image::memory(b).cache_width(w).into_widget(),
            None => Image::memory(b).into_widget(),
        };
        crate::Column::new([image(bytes.clone()), image(bytes.clone())])
    };
    t.pump_widget(two(None)).unwrap();
    assert_eq!(t.owner().image_decode_count(), 1, "two images, one decode");
    t.pump_widget(SizedBox::shrink()).unwrap();
    t.pump_widget(two(None)).unwrap();
    assert_eq!(t.owner().image_decode_count(), 1, "rebuilt from the cache");
    t.pump_widget(two(Some(4))).unwrap();
    assert_eq!(t.owner().image_decode_count(), 2, "another decode size");
    assert_eq!(drawn_images(&t)[0].1, (4, 4));
    assert_eq!(t.owner_mut().image_cache().len(), 2);
}

/// A unique path in the system temp directory, removed on drop.
struct TempFile(PathBuf);

impl TempFile {
    fn new(name: &str, bytes: &[u8]) -> Self {
        let path = std::env::temp_dir().join(format!("molt-widgets-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        Self(path)
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn file_images_decode_on_the_worker_behind_a_placeholder() {
    let file = TempFile::new("async.png", &png(12, 6, [9, 9, 9, 255]));
    let mut t = WidgetTester::new();
    t.pump_widget(top_left(Image::file(&file.0).width(30.0).height(30.0)))
        .unwrap();
    assert_eq!(
        image_size(&t),
        Size::new(30.0, 30.0),
        "an empty box of the given size"
    );
    assert!(drawn_images(&t).is_empty());
    assert!(t.owner().has_pending_async_work());
    assert_eq!(t.run_async().unwrap(), 1);
    assert!(!t.owner().has_pending_async_work());
    assert_eq!(
        drawn_images(&t),
        [(Rect::from_ltwh(9.0, 12.0, 12.0, 6.0), (12, 6))]
    );
    assert_eq!(t.owner().image_decode_count(), 1);

    // Without a size the placeholder is empty and the image sizes itself
    // once loaded.
    let mut t = WidgetTester::new();
    t.pump_widget(top_left(Image::file(&file.0))).unwrap();
    assert_eq!(image_size(&t), Size::ZERO);
    t.run_async().unwrap();
    assert_eq!(image_size(&t), Size::new(12.0, 6.0));
}

#[test]
fn large_memory_images_also_go_to_the_worker() {
    // 600 x 600 x 4 bytes is past the synchronous limit.
    let bytes = png(600, 600, [1, 2, 3, 255]);
    let mut t = WidgetTester::new();
    t.pump_widget(top_left(Image::memory(bytes))).unwrap();
    assert!(drawn_images(&t).is_empty());
    t.run_async().unwrap();
    assert_eq!(image_size(&t), Size::new(600.0, 600.0));
}

#[test]
fn corrupt_bytes_show_the_error_builder() {
    let seen = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&seen);
    let mut t = WidgetTester::new();
    t.pump_widget(top_left(Image::memory(vec![1, 2, 3, 4]).error_builder(
        move |_, error| {
            *sink.borrow_mut() = Some(error.clone());
            SizedBox::from_options(Some(7.0), Some(7.0))
                .into_widget()
                .with_key(Key::value("broken"))
        },
    )))
    .unwrap();
    assert_eq!(t.find_by_key(&Key::value("broken")).len(), 1);
    assert!(
        matches!(*seen.borrow(), Some(molt_image::ImageError::UnknownFormat)),
        "{seen:?}"
    );
    // A missing file fails on the worker.
    let mut t = WidgetTester::new();
    t.pump_widget(top_left(Image::file("/definitely/not/here.png").error_builder(
        |_, _| SizedBox::shrink().into_widget().with_key(Key::value("missing")),
    )))
    .unwrap();
    assert!(t.find_by_key(&Key::value("missing")).is_empty());
    t.run_async().unwrap();
    assert_eq!(t.find_by_key(&Key::value("missing")).len(), 1);
}

#[test]
fn gifs_advance_by_their_delays_and_stop_after_the_loop_count() {
    let mut t = WidgetTester::new();
    t.pump_widget(top_left(Image::memory(three_frame_gif(1))))
        .unwrap();
    let state = StateHandle::<ImageState>::new(find_one::<Image>(&t));
    let frame = |t: &WidgetTester| state.frame(t).unwrap();
    let color = |t: &WidgetTester| {
        let ops = ops(&t.display_list().unwrap());
        ops.iter()
            .find_map(|op| match op {
                DrawOp::DrawImageRect { image, .. } => Some(image.data()[..3].to_vec()),
                _ => None,
            })
            .unwrap()
    };
    t.pump().unwrap(); // First tick: elapsed 0.
    assert_eq!(frame(&t), 0);
    assert_eq!(color(&t), [255, 0, 0]);
    t.pump_duration(Duration::from_millis(99)).unwrap();
    assert_eq!(frame(&t), 0);
    t.pump_duration(Duration::from_millis(1)).unwrap();
    assert_eq!(frame(&t), 1, "100 ms in");
    assert_eq!(color(&t), [0, 255, 0]);
    t.pump_duration(Duration::from_millis(199)).unwrap();
    assert_eq!(frame(&t), 1);
    t.pump_duration(Duration::from_millis(1)).unwrap();
    assert_eq!(frame(&t), 2, "300 ms in");
    assert_eq!(color(&t), [0, 0, 255]);
    t.pump_duration(Duration::from_millis(300)).unwrap();
    assert_eq!(frame(&t), 0, "the second play starts at 600 ms");
    t.pump_duration(Duration::from_millis(150)).unwrap();
    assert_eq!(frame(&t), 1, "750 ms: 150 into the second play");
    t.pump_duration(Duration::from_millis(449)).unwrap();
    assert_eq!(frame(&t), 2, "1199 ms");
    assert!(t.owner().has_active_tickers());
    t.pump_duration(Duration::from_millis(1)).unwrap();
    assert_eq!(frame(&t), 2, "1200 ms: both plays done, the last frame stays");
    assert!(!t.owner().has_active_tickers(), "the ticker stopped");
    t.pump_duration(Duration::from_secs(5)).unwrap();
    assert_eq!(frame(&t), 2);
}

#[test]
fn gapless_playback_keeps_the_old_image_until_the_new_one_arrives() {
    let file = TempFile::new("gapless.png", &png(30, 30, [5, 5, 5, 255]));
    let first = png(10, 10, [200, 0, 0, 255]);
    for gapless in [true, false] {
        let mut t = WidgetTester::new();
        t.pump_widget(top_left(Image::memory(first.clone()).gapless_playback(gapless)))
            .unwrap();
        assert_eq!(drawn_images(&t)[0].1, (10, 10));
        t.pump_widget(top_left(Image::file(&file.0).gapless_playback(gapless)))
            .unwrap();
        if gapless {
            assert_eq!(drawn_images(&t)[0].1, (10, 10), "the old image stays");
        } else {
            assert!(drawn_images(&t).is_empty(), "blank while loading");
        }
        t.run_async().unwrap();
        assert_eq!(drawn_images(&t)[0].1, (30, 30));
    }
}

#[test]
fn frame_builder_semantics_and_raw_images() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&log);
    let mut t = WidgetTester::new();
    t.pump_widget(top_left(
        Image::memory(png(4, 4, [1, 1, 1, 255]))
            .semantic_label("A dot")
            .frame_builder(move |_, child, frame, sync| {
                sink.borrow_mut().push((frame, sync));
                child
            }),
    ))
    .unwrap();
    assert_eq!(*log.borrow(), [(Some(0), true)]);
    let sem = t.semantics();
    let node = sem
        .tree()
        .descendants(sem.root().unwrap())
        .filter_map(|id| sem.tree().get(id))
        .find(|n| n.flags().contains(SemanticsFlag::IsImage))
        .unwrap();
    assert_eq!(node.config().label, "A dot");

    // Excluded images leave no node.
    t.pump_widget(top_left(
        Image::memory(png(4, 4, [1, 1, 1, 255])).exclude_from_semantics(true),
    ))
    .unwrap();
    let sem = t.semantics();
    assert!(
        sem.tree()
            .descendants(sem.root().unwrap())
            .filter_map(|id| sem.tree().get(id))
            .all(|n| !n.flags().contains(SemanticsFlag::IsImage))
    );

    // A decoded image needs no decode.
    let raw = molt_paint::Image::new(3, 2, vec![0u8; 24]).unwrap();
    let mut t = WidgetTester::new();
    t.pump_widget(top_left(Image::from_image(raw))).unwrap();
    assert_eq!(image_size(&t), Size::new(3.0, 2.0));
    assert_eq!(t.owner().image_decode_count(), 0);
    assert!(matches!(
        t.owner()
            .widget(find_one::<Image>(&t))
            .and_then(|w| w.downcast_ref::<Image>())
            .map(Image::provider),
        Some(ImageProvider::Decoded(_))
    ));
}

#[test]
fn precached_images_build_without_decoding() {
    let bytes = png(6, 6, [3, 3, 3, 255]);
    let mut t = WidgetTester::new();
    let provider = ImageProvider::Source(molt_image::ImageSource::Memory(bytes.clone().into()));
    precache_image(t.owner_mut(), &provider, None, None);
    assert_eq!(t.owner().image_decode_count(), 1);
    t.pump_widget(top_left(Image::memory(bytes))).unwrap();
    assert_eq!(t.owner().image_decode_count(), 1);
    assert_eq!(drawn_images(&t)[0].1, (6, 6));

    // A file precached on the worker.
    let file = TempFile::new("precache.png", &png(5, 5, [3, 3, 3, 255]));
    let provider = ImageProvider::Source(molt_image::ImageSource::File(file.0.clone()));
    precache_image(t.owner_mut(), &provider, None, None);
    t.run_async().unwrap();
    assert_eq!(t.owner().image_decode_count(), 2);
    t.pump_widget(top_left(Image::file(&file.0))).unwrap();
    assert_eq!(drawn_images(&t)[0].1, (5, 5), "ready on the first frame");
    assert_eq!(t.owner().image_decode_count(), 2);
}

#[test]
fn decoration_images_paint_in_containers() {
    let image = molt_paint::Image::new(2, 2, vec![255u8; 16]).unwrap();
    let mut t = WidgetTester::new();
    t.pump_widget(top_left(Container::new().width(50.0).height(40.0).decoration(
        BoxDecoration::new().with_image(DecorationImage::new(image).with_fit(BoxFit::Fill)),
    )))
    .unwrap();
    assert_eq!(
        drawn_images(&t),
        [(Rect::from_ltwh(0.0, 0.0, 50.0, 40.0), (2, 2))]
    );
}

/// A finished job used to land in whichever pump came next, so a test that
/// looked at the state before the result depended on the worker being slow.
#[test]
fn finished_jobs_wait_for_run_async() {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut t = WidgetTester::new();
    t.owner_mut().set_async_wake(Some(std::sync::Arc::new(move || {
        let _ = tx.send(());
    })));
    let landed = Rc::new(std::cell::Cell::new(false));
    let flag = Rc::clone(&landed);
    t.owner_mut().spawn_async(|| 1, move |_, _| flag.set(true));
    // The worker is done and its result is in the channel.
    rx.recv().unwrap();
    t.pump_widget(SizedBox::shrink()).unwrap();
    assert!(!landed.get());
    assert!(t.owner().has_pending_async_work());
    assert_eq!(t.run_async().unwrap(), 1);
    assert!(landed.get());
}
