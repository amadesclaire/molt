//! Tickers, `TweenAnimationBuilder`, implicit animations and explicit
//! transitions, with exact values from a fake clock.

use std::cell::Cell;
use std::f64::consts::TAU;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::AnimationController;
use molt_core::{Affine, Alignment, BoxConstraints, EdgeInsets, Offset, Size};
use molt_paint::{DisplayList, DrawOp};
use molt_render::{
    LayoutCtx, RenderFractionalTranslation, RenderOpacity, RenderPadding, RenderPositionedBox,
    RenderTransform,
};

use super::{Log, assert_consistent, find_one, new_log, push, take};
use crate::testing::{SettleError, WidgetTester};
use crate::{
    AnimatedAlign, AnimatedContainer, AnimatedOpacity, AnimatedPadding, AnimatedPositioned, AnimatedRotation,
    AnimatedScale, AnimatedSlide, BuildCx, Center, Children, FadeTransition, GestureDetector,
    HitTestBehavior, IntoWidget, Key, RenderMut, RenderObjectWidget, RotationTransition, ScaleTransition,
    SizeTransition, SizedBox, SlideTransition, Stack, State, StateHandle, StatefulWidget,
    TweenAnimationBuilder, Widget,
};

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

// ---------------------------------------------------------------------------
// Layout counting.

/// Number of `RenderLayoutProbe` layouts, kept as a render tree service.
#[derive(Debug, Default)]
struct LayoutCount(usize);

/// A pass-through box that counts its layouts. Placed above an animated
/// render object that gets loose constraints, it is laid out again whenever
/// that object is.
#[derive(Debug)]
struct RenderLayoutProbe;

impl molt_render::RenderObject for RenderLayoutProbe {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        if let Some(count) = ctx.service_mut::<LayoutCount>() {
            count.0 += 1;
        }
        match ctx.child() {
            Some(child) => {
                let size = ctx.layout_child(child, constraints);
                ctx.position_child(child, Offset::ZERO);
                size
            }
            None => constraints.smallest(),
        }
    }
}

struct LayoutProbe(Widget);

impl RenderObjectWidget for LayoutProbe {
    type Render = RenderLayoutProbe;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderLayoutProbe {
        RenderLayoutProbe
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, _render: &mut RenderMut<'_, RenderLayoutProbe>) {}

    fn children(&self) -> Children<'_> {
        Children::One(&self.0)
    }
}

/// `animated` under a probe at the root and a probe right above it, with
/// loose constraints from a `Center`.
fn probed<M>(animated: impl IntoWidget<M>) -> LayoutProbe {
    LayoutProbe(
        Center::new()
            .child(LayoutProbe(animated.into_widget()))
            .into_widget(),
    )
}

fn tester_with_probe() -> WidgetTester {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    t.owner_mut().insert_service(LayoutCount(0));
    t
}

fn layouts(t: &WidgetTester) -> usize {
    t.owner().service::<LayoutCount>().map_or(0, |c| c.0)
}

/// Every op, with embedded display lists flattened.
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

fn layer_opacities(t: &WidgetTester) -> Vec<f32> {
    ops(&t.display_list().unwrap())
        .into_iter()
        .filter_map(|op| match op {
            DrawOp::SaveLayer { opacity, .. } => Some(opacity),
            _ => None,
        })
        .collect()
}

fn render<R: molt_render::RenderObject + Clone>(t: &WidgetTester, element: crate::ElementId) -> R {
    let id = t.render_id(element).unwrap();
    t.owner().render_tree().object::<R>(id).unwrap().clone()
}

// ---------------------------------------------------------------------------
// TweenAnimationBuilder.

fn tween_box(begin: f64, end: f64, ends: &Rc<Cell<u32>>) -> TweenAnimationBuilder<f64> {
    let ends = Rc::clone(ends);
    TweenAnimationBuilder::new(end, ms(1000), |_cx, value: &f64, _child| {
        SizedBox::new(*value, 10.0).into_widget()
    })
    .begin(begin)
    .on_end(move |_| ends.set(ends.get() + 1))
}

fn width(t: &WidgetTester) -> f64 {
    t.size(find_one::<SizedBox>(t)).unwrap().width
}

#[test]
fn tween_builder_runs_linearly_with_exact_values() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    let ends = Rc::new(Cell::new(0));
    t.pump_widget(Center::new().child(tween_box(0.0, 100.0, &ends)))
        .unwrap();
    assert_eq!(width(&t), 0.0);
    assert!(t.owner().has_active_tickers());
    // As with a Flutter ticker, the first tick comes on the next frame, at
    // zero elapsed time.
    t.pump().unwrap();
    assert_eq!(width(&t), 0.0);
    t.pump_duration(ms(250)).unwrap();
    assert_eq!(width(&t), 25.0);
    t.pump_duration(ms(250)).unwrap();
    assert_eq!(width(&t), 50.0, "halfway");
    t.pump_duration(ms(250)).unwrap();
    assert_eq!(width(&t), 75.0);
    assert_eq!(ends.get(), 0);
    t.pump_duration(ms(250)).unwrap();
    assert_eq!(width(&t), 100.0, "end");
    // As in Flutter, a run is done only once time passes its duration, so
    // the ticker runs one frame more.
    assert_eq!(ends.get(), 0);
    assert!(t.owner().has_active_tickers());
    t.pump_duration(ms(16)).unwrap();
    assert_eq!(width(&t), 100.0);
    assert_eq!(ends.get(), 1, "on_end once");
    assert!(!t.owner().has_active_tickers(), "the ticker stops when done");
    t.pump_duration(ms(250)).unwrap();
    assert_eq!(ends.get(), 1);
    assert_consistent(&t);
}

#[test]
fn tween_builder_without_begin_does_not_animate_at_first() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    t.pump_widget(Center::new().child(TweenAnimationBuilder::new(
        40.0,
        ms(1000),
        |_cx, v: &f64, _child| SizedBox::new(*v, 10.0).into_widget(),
    )))
    .unwrap();
    assert_eq!(width(&t), 40.0);
    assert!(!t.owner().has_active_tickers());
}

#[test]
fn retargeting_mid_flight_starts_from_the_current_value() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    let ends = Rc::new(Cell::new(0));
    t.pump_widget(Center::new().child(tween_box(0.0, 100.0, &ends)))
        .unwrap();
    t.pump().unwrap();
    t.pump_duration(ms(500)).unwrap();
    assert_eq!(width(&t), 50.0);

    t.pump_widget(Center::new().child(tween_box(0.0, 0.0, &ends)))
        .unwrap();
    assert_eq!(width(&t), 50.0, "no jump");
    t.pump().unwrap();
    assert_eq!(width(&t), 50.0, "the new run starts at the next frame");
    t.pump_duration(ms(250)).unwrap();
    assert_eq!(width(&t), 37.5, "a quarter of the way from 50 to 0");
    t.pump_duration(ms(750)).unwrap();
    assert_eq!(width(&t), 0.0);
    t.pump_duration(ms(16)).unwrap();
    assert_eq!(ends.get(), 1, "only the finished run ends");
    assert!(!t.owner().has_active_tickers());
}

#[test]
fn unmounting_a_ticking_state_stops_its_ticker() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    let ends = Rc::new(Cell::new(0));
    t.pump_widget(Center::new().child(tween_box(0.0, 100.0, &ends)))
        .unwrap();
    t.pump_duration(ms(100)).unwrap();
    assert_eq!(t.owner().active_ticker_count(), 1);
    t.pump_widget(Center::new().child(SizedBox::new(1.0, 1.0)))
        .unwrap();
    assert!(!t.owner().has_active_tickers());
    t.pump_duration(ms(2000)).unwrap();
    assert_eq!(ends.get(), 0);
}

#[test]
fn pump_and_settle_settles_and_counts_frames() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    let ends = Rc::new(Cell::new(0));
    t.pump_widget(Center::new().child(tween_box(0.0, 100.0, &ends)))
        .unwrap();
    // First frame at 16 ms ticks at zero; the run needs 1000 ms more, which
    // the 63rd frame after it reaches (63 * 16 = 1008).
    assert_eq!(t.pump_and_settle(), Ok(64));
    assert_eq!(width(&t), 100.0);
    assert_eq!(ends.get(), 1);
    assert_eq!(t.now(), ms(64 * 16));
    // Already settled: one frame.
    assert_eq!(t.pump_and_settle(), Ok(1));
}

// ---------------------------------------------------------------------------
// Tickers driven by hand.

/// Ticks forever and logs each elapsed time.
struct Forever {
    name: &'static str,
    log: Log,
    child: Option<Widget>,
}

struct ForeverState;

impl StatefulWidget for Forever {
    type State = ForeverState;

    fn create_state(&self) -> ForeverState {
        ForeverState
    }
}

impl State<Forever> for ForeverState {
    fn init_state(&mut self, _w: &Forever, cx: &mut BuildCx<'_>) {
        assert!(cx.start_ticker());
        assert!(!cx.start_ticker(), "a second start keeps the running ticker");
        assert!(cx.is_ticker_active());
    }

    fn on_tick(&mut self, w: &Forever, _cx: &mut BuildCx<'_>, elapsed: Duration) {
        push(&w.log, format!("{} {}", w.name, elapsed.as_millis()));
    }

    fn build(&mut self, w: &Forever, _cx: &mut BuildCx<'_>) -> Widget {
        w.child
            .clone()
            .unwrap_or_else(|| SizedBox::shrink().into_widget())
    }
}

#[test]
fn ticks_run_in_tree_order_with_elapsed_since_the_first_frame() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_duration(ms(1000)).unwrap();
    t.pump_widget(Forever {
        name: "outer",
        log: log.clone(),
        child: Some(
            Forever {
                name: "inner",
                log: log.clone(),
                child: None,
            }
            .into_widget(),
        ),
    })
    .unwrap();
    assert!(take(&log).is_empty(), "no tick in the frame that started them");
    t.pump_duration(ms(16)).unwrap();
    t.pump_duration(ms(16)).unwrap();
    assert_eq!(take(&log), ["outer 0", "inner 0", "outer 16", "inner 16"]);
    assert_eq!(t.owner().active_ticker_count(), 2);

    assert_eq!(
        t.pump_and_settle_with(ms(16), 10),
        Err(SettleError::Timeout { frames: 10 })
    );
}

/// Owns a controller started from a tap, and shows it through a
/// `FadeTransition`, like an explicit animation in Flutter.
struct Fader {
    log: Log,
}

struct FaderState {
    controller: AnimationController,
}

impl StatefulWidget for Fader {
    type State = FaderState;

    fn create_state(&self) -> FaderState {
        FaderState {
            controller: AnimationController::new(ms(1000)),
        }
    }
}

impl State<Fader> for FaderState {
    fn on_tick(&mut self, w: &Fader, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let result = self.controller.tick(elapsed);
        if result.changed {
            cx.mark_needs_build();
        }
        if !result.animating {
            assert!(cx.stop_ticker());
            push(&w.log, "done");
        }
    }

    fn build(&mut self, _w: &Fader, cx: &mut BuildCx<'_>) -> Widget {
        let handle: StateHandle<Self> = cx.handle();
        GestureDetector::new()
            .behavior(HitTestBehavior::Opaque)
            .on_tap(move |ecx| {
                handle.set_state(ecx, |s| {
                    s.controller.forward(None);
                });
                assert!(handle.start_ticker(ecx));
                assert!(handle.is_ticker_active(ecx));
            })
            .child(FadeTransition::new(self.controller.value()).child(SizedBox::new(50.0, 50.0)))
            .into_widget()
    }
}

#[test]
fn explicit_transition_driven_from_an_event_paints_only() {
    let log = new_log();
    let mut t = tester_with_probe();
    t.pump_widget(probed(Fader { log: log.clone() })).unwrap();
    let fade = find_one::<FadeTransition>(&t);
    assert_eq!(render::<RenderOpacity>(&t, fade).opacity, 0.0);
    assert!(!t.owner().has_active_tickers());

    assert_eq!(t.tap(fade), 1);
    let before = layouts(&t);
    t.pump().unwrap();
    t.pump_duration(ms(500)).unwrap();
    assert_eq!(render::<RenderOpacity>(&t, fade).opacity, 0.5);
    assert_eq!(layer_opacities(&t), [0.5]);
    t.pump_duration(ms(250)).unwrap();
    assert_eq!(layer_opacities(&t), [0.75]);
    t.pump_duration(ms(250)).unwrap();
    assert_eq!(render::<RenderOpacity>(&t, fade).opacity, 1.0);
    assert!(take(&log).is_empty());
    t.pump_duration(ms(16)).unwrap();
    assert_eq!(take(&log), ["done"]);
    assert!(!t.owner().has_active_tickers());
    assert_eq!(layouts(&t), before, "a fade never lays out");
}

// ---------------------------------------------------------------------------
// Implicit widgets.

#[test]
fn animated_opacity_reaches_target_and_paints_only() {
    let mut t = tester_with_probe();
    let app = |o: f64| probed(AnimatedOpacity::new(o, ms(1000)).child(SizedBox::new(50.0, 50.0)));
    t.pump_widget(app(1.0)).unwrap();
    assert!(!t.owner().has_active_tickers());
    let before = layouts(&t);
    assert_eq!(before, 2, "both probes laid out once");

    t.pump_widget(app(0.0)).unwrap();
    t.pump().unwrap();
    t.pump_duration(ms(500)).unwrap();
    let opacity = find_one::<crate::Opacity>(&t);
    assert_eq!(render::<RenderOpacity>(&t, opacity).opacity, 0.5);
    let mid = t.display_list().unwrap();
    t.pump_duration(ms(250)).unwrap();
    assert_eq!(render::<RenderOpacity>(&t, opacity).opacity, 0.25);
    assert_ne!(t.display_list().unwrap(), mid, "each frame repaints");
    t.pump_and_settle().unwrap();
    assert_eq!(render::<RenderOpacity>(&t, opacity).opacity, 0.0);
    assert_eq!(layouts(&t), before, "zero layouts during the animation");
}

#[test]
fn animated_scale_rotation_and_slide_paint_only() {
    let mut t = tester_with_probe();
    let app =
        |v: f64| {
            probed(AnimatedScale::new(1.0 + v, ms(1000)).child(
                AnimatedRotation::new(v, ms(1000)).child(
                    AnimatedSlide::new(Offset::new(v, 0.0), ms(1000)).child(SizedBox::new(40.0, 40.0)),
                ),
            ))
        };
    t.pump_widget(app(0.0)).unwrap();
    let before = layouts(&t);
    t.pump_widget(app(1.0)).unwrap();
    t.pump().unwrap();
    t.pump_duration(ms(500)).unwrap();

    let transforms: Vec<RenderTransform> = t
        .find_by_type::<crate::Transform>()
        .into_iter()
        .map(|e| render::<RenderTransform>(&t, e))
        .collect();
    assert_eq!(transforms.len(), 2);
    assert_eq!(transforms[0].transform, Affine::scale(1.5, 1.5));
    assert_eq!(transforms[0].alignment, Some(Alignment::CENTER));
    assert_eq!(transforms[1].transform, Affine::rotate(0.5 * TAU));
    let slide = find_one::<crate::FractionalTranslation>(&t);
    assert_eq!(
        render::<RenderFractionalTranslation>(&t, slide).translation,
        Offset::new(0.5, 0.0)
    );

    t.pump_and_settle().unwrap();
    let scale = t.find_by_type::<crate::Transform>()[0];
    assert_eq!(
        render::<RenderTransform>(&t, scale).transform,
        Affine::scale(2.0, 2.0)
    );
    assert_eq!(
        render::<RenderFractionalTranslation>(&t, slide).translation,
        Offset::new(1.0, 0.0)
    );
    assert_eq!(layouts(&t), before, "transforms only repaint");
}

#[test]
fn animated_padding_relays_out_each_frame() {
    let mut t = tester_with_probe();
    let app =
        |p: f64| probed(AnimatedPadding::new(EdgeInsets::all(p), ms(1000)).child(SizedBox::new(10.0, 10.0)));
    t.pump_widget(app(0.0)).unwrap();
    let before = layouts(&t);
    t.pump_widget(app(20.0)).unwrap();
    t.pump().unwrap();
    t.pump_duration(ms(500)).unwrap();
    let padding = find_one::<crate::Padding>(&t);
    assert_eq!(
        render::<RenderPadding>(&t, padding).padding,
        EdgeInsets::all(10.0)
    );
    assert_eq!(t.size(padding), Some(Size::new(30.0, 30.0)));
    assert!(
        layouts(&t) > before,
        "padding changes layout, and the probe sees it"
    );
    t.pump_and_settle().unwrap();
    assert_eq!(t.size(padding), Some(Size::new(50.0, 50.0)));
}

#[test]
fn animated_align_and_positioned_reach_their_targets() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    let app = |right: bool| {
        Stack::new([
            AnimatedAlign::new(
                if right {
                    Alignment::CENTER_RIGHT
                } else {
                    Alignment::CENTER_LEFT
                },
                ms(1000),
            )
            .child(SizedBox::new(20.0, 20.0).with_key(Key::value(1_u32)))
            .into_widget(),
            AnimatedPositioned::new(SizedBox::new(10.0, 10.0).with_key(Key::value(2_u32)), ms(1000))
                .left(if right { 100.0 } else { 0.0 })
                .top(0.0)
                .into_widget(),
        ])
        .fit(molt_core::StackFit::Expand)
    };
    t.pump_widget(app(false)).unwrap();
    let aligned = t.find_by_key(&Key::value(1_u32))[0];
    let positioned = t.find_by_key(&Key::value(2_u32))[0];
    assert_eq!(t.rect(aligned).map(|r| r.left), Some(0.0));
    t.pump_widget(app(true)).unwrap();
    t.pump().unwrap();
    t.pump_duration(ms(500)).unwrap();
    let align = find_one::<crate::Align>(&t);
    assert_eq!(
        render::<RenderPositionedBox>(&t, align).alignment,
        Alignment::new(0.0, 0.0)
    );
    assert_eq!(t.rect(aligned).map(|r| r.left), Some(90.0));
    assert_eq!(t.rect(positioned).map(|r| r.left), Some(50.0));
    t.pump_and_settle().unwrap();
    assert_eq!(t.rect(aligned).map(|r| r.left), Some(180.0));
    assert_eq!(t.rect(positioned).map(|r| r.left), Some(100.0));
    assert_consistent(&t);
}

#[test]
fn animated_container_animates_size_and_color() {
    let mut t = WidgetTester::with_size(Size::new(200.0, 100.0));
    let app = |w: f64, c: molt_core::Color| {
        Center::new().child(AnimatedContainer::new(ms(1000)).width(w).height(20.0).color(c))
    };
    let black = molt_core::Color::BLACK;
    let white = molt_core::Color::WHITE;
    t.pump_widget(app(20.0, black)).unwrap();
    let container = find_one::<AnimatedContainer>(&t);
    assert_eq!(t.size(container), Some(Size::new(20.0, 20.0)));
    t.pump_widget(app(100.0, white)).unwrap();
    t.pump().unwrap();
    t.pump_duration(ms(500)).unwrap();
    assert_eq!(t.size(container), Some(Size::new(60.0, 20.0)));
    let colored = find_one::<crate::ColoredBox>(&t);
    let color = render::<molt_render::RenderColoredBox>(&t, colored).color;
    assert_eq!(color, molt_core::Color::lerp(black, white, 0.5));
    t.pump_and_settle().unwrap();
    assert_eq!(t.size(container), Some(Size::new(100.0, 20.0)));
    assert_eq!(render::<molt_render::RenderColoredBox>(&t, colored).color, white);
}

// ---------------------------------------------------------------------------
// Explicit transitions with values passed in.

#[test]
fn transitions_map_values_to_render_objects() {
    let mut t = tester_with_probe();
    let app = |v: f64| {
        probed(
            ScaleTransition::new(v).child(
                RotationTransition::new(v / 4.0)
                    .child(SlideTransition::new(Offset::new(0.0, v)).child(SizedBox::new(30.0, 30.0))),
            ),
        )
    };
    t.pump_widget(app(1.0)).unwrap();
    let before = layouts(&t);
    t.pump_widget(app(0.5)).unwrap();
    let scale = find_one::<ScaleTransition>(&t);
    let rotation = find_one::<RotationTransition>(&t);
    let slide = find_one::<SlideTransition>(&t);
    assert_eq!(
        render::<RenderTransform>(&t, scale).transform,
        Affine::scale(0.5, 0.5)
    );
    assert_eq!(
        render::<RenderTransform>(&t, rotation).transform,
        Affine::rotate(0.125 * TAU)
    );
    assert_eq!(
        render::<RenderFractionalTranslation>(&t, slide).translation,
        Offset::new(0.0, 0.5)
    );
    assert_eq!(layouts(&t), before);

    t.pump_widget(Center::new().child(SizeTransition::new(0.25).child(SizedBox::new(40.0, 100.0))))
        .unwrap();
    let size = find_one::<SizeTransition>(&t);
    // The align expands along the other axis, as in Flutter.
    assert_eq!(t.size(size), Some(Size::new(200.0, 25.0)));
    t.pump_widget(
        Center::new().child(
            SizeTransition::new(0.5)
                .axis(molt_core::Axis::Horizontal)
                .child(SizedBox::new(40.0, 100.0)),
        ),
    )
    .unwrap();
    assert_eq!(t.size(size), Some(Size::new(20.0, 100.0)));
}

#[test]
fn a_ticker_moves_with_its_state_under_a_global_key() {
    let log = new_log();
    let key = crate::GlobalKey::new();
    let ticking = |log: &Log| {
        Forever {
            name: "moved",
            log: log.clone(),
            child: None,
        }
        .with_key(&key)
    };
    let mut t = WidgetTester::new();
    t.pump_widget(Center::new().child(ticking(&log))).unwrap();
    t.pump_duration(ms(10)).unwrap();
    let element = t.owner().element_for(&key).unwrap();
    t.pump_widget(Center::new().child(SizedBox::new(5.0, 5.0).child(ticking(&log))))
        .unwrap();
    assert_eq!(t.owner().element_for(&key), Some(element), "same state");
    assert!(StateHandle::<ForeverState>::new(element).is_ticker_active(&t));
    t.pump_duration(ms(10)).unwrap();
    // The second pump_widget ticks at the same time as the frame before it.
    assert_eq!(take(&log), ["moved 0", "moved 0", "moved 10"]);
    // Not a stateful element: refused.
    let center = find_one::<Center>(&t);
    assert!(!StateHandle::<ForeverState>::new(center).start_ticker(&mut t));
}
