use molt_animation::{Simulation, SpringDescription, Tolerance};

use crate::*;

fn m(min: f64, max: f64, pixels: f64, viewport: f64) -> FixedScrollMetrics {
    FixedScrollMetrics::new(min, max, pixels, viewport)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn base_defaults() {
    let p = BaseScrollPhysics::new();
    let pos = m(0.0, 1000.0, 100.0, 500.0);
    assert_eq!(p.apply_physics_to_user_offset(&pos, 7.0), 7.0);
    assert_eq!(p.apply_boundary_conditions(&pos, -50.0), 0.0);
    assert!(p.create_ballistic_simulation(&pos, 1000.0).is_none());
    assert_eq!(p.spring(), default_scroll_spring());
    assert_eq!(p.min_fling_distance(), 18.0);
    assert_eq!(p.min_fling_velocity(), 50.0);
    assert_eq!(p.max_fling_velocity(), 8000.0);
    assert_eq!(p.carried_momentum(1000.0), 0.0);
    assert_eq!(p.drag_start_distance_motion_threshold(), None);
    assert!(p.allow_implicit_scrolling());
    assert!(p.allow_user_scrolling());
    assert_eq!(
        p.adjust_position_for_new_dimensions(&pos, &pos.with_pixels(42.0), false, 0.0),
        42.0
    );
    assert!(p.recommend_deferred_loading(2001.0, &pos, 2000.0));
    assert!(!p.recommend_deferred_loading(-1999.0, &pos, 2000.0));
}

#[test]
fn default_tolerance_scales_with_device_pixel_ratio() {
    let p = BaseScrollPhysics::new();
    assert_eq!(
        p.tolerance_for(&m(0.0, 1.0, 0.0, 1.0)),
        Tolerance::new(1.0, 1e-3, 20.0)
    );
    let t = p.tolerance_for(&m(0.0, 1.0, 0.0, 1.0).with_device_pixel_ratio(2.0));
    assert_eq!(t, Tolerance::new(0.5, 1e-3, 10.0));
    assert_eq!(default_scroll_tolerance(f64::NAN), default_scroll_tolerance(1.0));
    assert_eq!(default_scroll_tolerance(0.0), default_scroll_tolerance(1.0));
}

#[test]
fn should_accept_user_offset_rules() {
    let fits = m(0.0, 0.0, 0.0, 500.0);
    let scrolls = m(0.0, 100.0, 0.0, 500.0);
    // Parentless base: only when there is a range or pixels is off zero.
    assert!(!ClampingScrollPhysics::new().should_accept_user_offset(&fits));
    assert!(ClampingScrollPhysics::new().should_accept_user_offset(&scrolls));
    assert!(ClampingScrollPhysics::new().should_accept_user_offset(&fits.with_pixels(3.0)));
    assert!(AlwaysScrollableScrollPhysics::new().should_accept_user_offset(&fits));
    assert!(!NeverScrollableScrollPhysics::new().should_accept_user_offset(&scrolls));
    // The chain: clamping over never-scrollable refuses; always over clamping accepts.
    assert!(
        !ClampingScrollPhysics::new()
            .with_parent(NeverScrollableScrollPhysics::new())
            .should_accept_user_offset(&scrolls)
    );
    assert!(
        ClampingScrollPhysics::new()
            .with_parent(AlwaysScrollableScrollPhysics::new())
            .should_accept_user_offset(&fits)
    );
    assert!(!NeverScrollableScrollPhysics::new().allow_implicit_scrolling());
}

#[test]
fn apply_to_appends_ancestor() {
    let chain = BouncingScrollPhysics::new().apply_to(Some(&AlwaysScrollableScrollPhysics::new()));
    let fits = m(0.0, 0.0, 0.0, 500.0);
    assert!(chain.should_accept_user_offset(&fits));
    let deep = ClampingScrollPhysics::new()
        .with_parent(RangeMaintainingScrollPhysics::new())
        .apply_to(Some(&NeverScrollableScrollPhysics::new()));
    let p1 = deep.parent().unwrap();
    assert!(p1.parent().is_some());
    assert!(!deep.should_accept_user_offset(&m(0.0, 100.0, 0.0, 500.0)));
    let cloned = deep.clone();
    assert!(!cloned.should_accept_user_offset(&m(0.0, 100.0, 0.0, 500.0)));
    let none = ClampingScrollPhysics::new().apply_to(None);
    assert!(none.parent().is_none());
}

#[test]
fn clamping_boundary_conditions() {
    let p = ClampingScrollPhysics::new();
    // Underscroll from the start edge: everything refused.
    assert_eq!(
        p.apply_boundary_conditions(&m(0.0, 1000.0, 0.0, 500.0), -10.0),
        -10.0
    );
    // Overscroll from the end edge.
    assert_eq!(
        p.apply_boundary_conditions(&m(0.0, 1000.0, 1000.0, 500.0), 1010.0),
        10.0
    );
    // Hitting the start edge from 5: the 10 past it are refused.
    assert_eq!(
        p.apply_boundary_conditions(&m(0.0, 1000.0, 5.0, 500.0), -10.0),
        -10.0
    );
    // Hitting the end edge from 995.
    assert_eq!(
        p.apply_boundary_conditions(&m(0.0, 1000.0, 995.0, 500.0), 1012.5),
        12.5
    );
    // Moving within the range.
    assert_eq!(
        p.apply_boundary_conditions(&m(0.0, 1000.0, 500.0, 500.0), 600.0),
        0.0
    );
    // Moving back into range from out of range is allowed.
    assert_eq!(
        p.apply_boundary_conditions(&m(0.0, 1000.0, -20.0, 500.0), -5.0),
        0.0
    );
    // Non-zero minimum.
    assert_eq!(
        p.apply_boundary_conditions(&m(-100.0, 0.0, -90.0, 500.0), -130.0),
        -30.0
    );
}

#[test]
fn clamping_ballistic() {
    let p = ClampingScrollPhysics::new();
    let pos = m(0.0, 1000.0, 300.0, 500.0);
    // Under the tolerance velocity (20): nothing.
    assert!(p.create_ballistic_simulation(&pos, 19.0).is_none());
    // At an edge heading out: nothing.
    assert!(
        p.create_ballistic_simulation(&pos.with_pixels(1000.0), 500.0)
            .is_none()
    );
    assert!(
        p.create_ballistic_simulation(&pos.with_pixels(0.0), -500.0)
            .is_none()
    );
    // A fling is the clamping simulation.
    let sim = p.create_ballistic_simulation(&pos, 1000.0).unwrap();
    let reference = ClampingScrollSimulation::new(300.0, 1000.0);
    assert_eq!(sim.x(0.2), reference.x(0.2));
    assert_eq!(sim.tolerance(), Tolerance::new(1.0, 1e-3, 20.0));
    // Out of range: a spring back to the edge, velocity min(0, v).
    let back = p
        .create_ballistic_simulation(&pos.with_pixels(1050.0), 300.0)
        .unwrap();
    assert_eq!(back.dx(0.0), 0.0);
    let back = p
        .create_ballistic_simulation(&pos.with_pixels(-30.0), -300.0)
        .unwrap();
    assert!((back.dx(0.0) + 300.0).abs() < 1e-9);
    let done = (0..10_000)
        .map(|i| f64::from(i) * 0.01)
        .find(|&t| back.is_done(t))
        .unwrap();
    assert_eq!(back.x(done), 0.0);
}

#[test]
fn bouncing_user_offset_resistance() {
    let p = BouncingScrollPhysics::new();
    // In range: unchanged.
    assert_eq!(
        p.apply_physics_to_user_offset(&m(0.0, 1000.0, 500.0, 500.0), 10.0),
        10.0
    );
    // 50 past the start, pulling further (offset +10 lowers pixels):
    // friction 0.52 * (1 - 50/500)^2 = 0.4212, so 10 * 0.4212.
    let past_start = m(0.0, 1000.0, -50.0, 500.0);
    assert!(close(p.friction_factor(0.1), 0.4212));
    assert!(close(p.apply_physics_to_user_offset(&past_start, 10.0), 4.212));
    // Easing back (offset -10): friction 0.52 * (1 - 40/500)^2 = 0.440128.
    assert!(close(
        p.apply_physics_to_user_offset(&past_start, -10.0),
        -4.40128
    ));
    // Past the end, mirrored: pulling further is a positive pixel move, i.e.
    // a negative offset.
    let past_end = m(0.0, 1000.0, 1050.0, 500.0);
    assert!(close(p.apply_physics_to_user_offset(&past_end, -10.0), -4.212));
    assert!(close(p.apply_physics_to_user_offset(&past_end, 10.0), 4.40128));
    // When the delta exceeds what the overscroll allows, Flutter's
    // `_applyFriction` returns the overscroll plus the rest of the delta:
    // 1 past, gamma 0.52 * (1 - 1/500)^2 = 0.51792208, limit 1/gamma,
    // result 1 + (10 - 1/gamma).
    let gamma = 0.52 * (1.0 - 1.0 / 500.0_f64).powi(2);
    let expected = 1.0 + (10.0 - 1.0 / gamma);
    assert!(close(
        p.apply_physics_to_user_offset(&m(0.0, 1000.0, -1.0, 500.0), 10.0),
        expected
    ));
    assert!(close(expected, 9.069_207_630_615_015));
}

#[test]
fn bouncing_fast_rate() {
    let p = BouncingScrollPhysics::with_deceleration_rate(ScrollDecelerationRate::Fast);
    let past_start = m(0.0, 1000.0, -50.0, 500.0);
    // Tension: 0.26 * 0.81 = 0.2106.
    assert!(close(p.apply_physics_to_user_offset(&past_start, 10.0), 2.106));
    // Easing is free with the fast rate.
    assert_eq!(p.apply_physics_to_user_offset(&past_start, -10.0), -10.0);
    assert_eq!(p.max_fling_velocity(), 64000.0);
    assert_eq!(p.spring(), SpringDescription::with_damping_ratio(0.3, 75.0, 1.3));
    let normal = BouncingScrollPhysics::new();
    assert_eq!(normal.max_fling_velocity(), 8000.0);
    assert_eq!(normal.spring(), default_scroll_spring());
}

#[test]
fn bouncing_constants_and_ballistic() {
    let p = BouncingScrollPhysics::new();
    assert_eq!(
        p.apply_boundary_conditions(&m(0.0, 1000.0, 0.0, 500.0), -100.0),
        0.0
    );
    assert_eq!(p.min_fling_velocity(), 100.0);
    assert_eq!(p.drag_start_distance_motion_threshold(), Some(3.5));
    // carried momentum: sign(v) * min(0.000816 * |v|^1.967, 40000).
    assert!((p.carried_momentum(1000.0) - 649.666_029_940_532_4).abs() < 1e-9);
    assert!((p.carried_momentum(-5000.0) + 15_401.540_325_180_707).abs() < 1e-7);
    assert_eq!(p.carried_momentum(1e6), 40000.0);
    assert_eq!(p.carried_momentum(0.0), 0.0);
    // Rubber band spring: lambda = ln 2 / 0.07.
    let rb = BouncingScrollPhysics::rubber_band_spring();
    assert!((rb.stiffness - 9_805_163.549_351_046).abs() < 1e-3);
    assert!((rb.damping - 990_220.160_045_358_2).abs() < 1e-6);
    // Stationary in range: nothing. Moving: a bouncing simulation.
    let pos = m(0.0, 1000.0, 500.0, 500.0);
    assert!(p.create_ballistic_simulation(&pos, 10.0).is_none());
    assert!(p.create_ballistic_simulation(&pos, 30.0).is_some());
    // Stationary out of range: rubber band back to the edge, fast (half life
    // 0.07 s, so after 0.07 s about half the 100 overscroll remains).
    let sim = p
        .create_ballistic_simulation(&pos.with_pixels(-100.0), 0.0)
        .unwrap();
    assert!((sim.x(0.07) + 50.0).abs() < 0.1, "{}", sim.x(0.07));
}

#[test]
fn range_maintaining_adjustments() {
    let p = RangeMaintainingScrollPhysics::new();
    // Shrinking content while in range at rest: clamp into the new range.
    let old = m(0.0, 1000.0, 800.0, 500.0);
    let new = m(0.0, 300.0, 800.0, 500.0);
    assert_eq!(
        p.adjust_position_for_new_dimensions(&old, &new, false, 0.0),
        300.0
    );
    // While moving: left alone.
    assert_eq!(
        p.adjust_position_for_new_dimensions(&old, &new, true, 50.0),
        800.0
    );
    // Overscrolled past the end when the content shrinks: keep the overscroll.
    let old = m(0.0, 1000.0, 1040.0, 500.0);
    let new = m(0.0, 600.0, 1040.0, 500.0);
    assert_eq!(
        p.adjust_position_for_new_dimensions(&old, &new, false, 0.0),
        640.0
    );
    // Overscrolled past the start when the minimum grows.
    let old = m(0.0, 1000.0, -30.0, 500.0);
    let new = m(100.0, 1000.0, -30.0, 500.0);
    assert_eq!(p.adjust_position_for_new_dimensions(&old, &new, false, 0.0), 70.0);
    // Pixels changed on purpose during the resize: not clamped (finite extents).
    let old = m(0.0, 1000.0, 800.0, 500.0);
    let new = m(0.0, 300.0, 900.0, 500.0);
    assert_eq!(
        p.adjust_position_for_new_dimensions(&old, &new, false, 0.0),
        900.0
    );
    // Already out of range before: not snapped.
    let old = m(0.0, 1000.0, 1100.0, 500.0);
    let new = m(0.0, 1000.0, 1100.0, 600.0);
    assert_eq!(
        p.adjust_position_for_new_dimensions(&old, &new, false, 0.0),
        1100.0
    );
}

#[test]
fn page_physics_targets() {
    let p = PageScrollPhysics::new().with_parent(ClampingScrollPhysics::new());
    let pos = m(0.0, 1600.0, 500.0, 400.0);
    let settle = |sim: Box<dyn molt_animation::Simulation>| {
        let t = (0..100_000)
            .map(|i| f64::from(i) * 0.001)
            .find(|&t| sim.is_done(t))
            .unwrap();
        sim.x(t)
    };
    // Page 1.25 at rest: nearest page 1.
    assert_eq!(settle(p.create_ballistic_simulation(&pos, 0.0).unwrap()), 400.0);
    // Same place, flung forward: page 2.
    assert_eq!(settle(p.create_ballistic_simulation(&pos, 100.0).unwrap()), 800.0);
    // Page 1.75 flung back: page 1.
    let pos = pos.with_pixels(700.0);
    assert_eq!(
        settle(p.create_ballistic_simulation(&pos, -100.0).unwrap()),
        400.0
    );
    // Page 1.75 at rest: page 2. Velocity within tolerance counts as rest.
    assert_eq!(settle(p.create_ballistic_simulation(&pos, 15.0).unwrap()), 800.0);
    // Exactly on a page at rest: nothing.
    assert!(
        p.create_ballistic_simulation(&pos.with_pixels(800.0), 0.0)
            .is_none()
    );
    // At an edge heading out: the parent's answer (clamping: nothing).
    assert!(
        p.create_ballistic_simulation(&pos.with_pixels(1600.0), 500.0)
            .is_none()
    );
    // Past the end at rest: the parent's spring back to the edge.
    assert_eq!(
        settle(
            p.create_ballistic_simulation(&pos.with_pixels(1650.0), 0.0)
                .unwrap()
        ),
        1600.0
    );
    assert!(!p.allow_implicit_scrolling());
}

#[test]
fn page_physics_with_viewport_fraction() {
    // Pages 0.5 * 400 = 200 long.
    let p = PageScrollPhysics::new().with_viewport_fraction(0.5);
    assert_eq!(p.viewport_fraction(), 0.5);
    let pos = m(0.0, 1600.0, 290.0, 400.0);
    let sim = p.create_ballistic_simulation(&pos, 0.0).unwrap();
    let t = (0..100_000)
        .map(|i| f64::from(i) * 0.001)
        .find(|&t| sim.is_done(t))
        .unwrap();
    assert_eq!(sim.x(t), 200.0);
    assert_eq!(
        PageScrollPhysics::new()
            .with_viewport_fraction(f64::NAN)
            .viewport_fraction(),
        1.0
    );
}

#[test]
fn fixed_extent_physics() {
    let p = FixedExtentScrollPhysics::new(50.0).with_parent(ClampingScrollPhysics::new());
    assert_eq!(p.item_extent(), 50.0);
    assert_eq!(p.item_from_offset(124.0, 0.0, 1000.0), 2.0);
    assert_eq!(p.item_from_offset(126.0, 0.0, 1000.0), 3.0);
    let pos = m(0.0, 1000.0, 110.0, 300.0);
    let settle = |sim: Box<dyn molt_animation::Simulation>| {
        let t = (0..100_000)
            .map(|i| f64::from(i) * 0.001)
            .find(|&t| sim.is_done(t))
            .unwrap();
        sim.x(t)
    };
    // At rest near item 2: spring back to 100.
    // A plain spring (no snapping) stops within the 1 px distance tolerance.
    assert!((settle(p.create_ballistic_simulation(&pos, 0.0).unwrap()) - 100.0).abs() < 1.0);
    // A fling lands on a whole item.
    let sim = p.create_ballistic_simulation(&pos, 600.0).unwrap();
    let natural = ClampingScrollSimulation::new(110.0, 600.0).final_position();
    let item = (natural / 50.0).round() * 50.0;
    let end = settle(sim);
    assert!((end - item).abs() < 1.0, "{end} vs {item}");
    // Already on an item at rest: nothing.
    assert!(
        p.create_ballistic_simulation(&pos.with_pixels(100.0), 0.0)
            .is_none()
    );
    // A bad extent defers to the parent.
    let bad = FixedExtentScrollPhysics::new(0.0).with_parent(ClampingScrollPhysics::new());
    assert!(bad.create_ballistic_simulation(&pos, 0.0).is_none());
}

#[test]
fn platform_defaults() {
    let fits = m(0.0, 0.0, 0.0, 500.0);
    let android = platform_default_physics(false);
    assert_eq!(
        android.apply_boundary_conditions(&m(0.0, 1000.0, 0.0, 500.0), -5.0),
        -5.0
    );
    assert!(!android.should_accept_user_offset(&fits));
    let ios = platform_default_physics(true);
    assert_eq!(
        ios.apply_boundary_conditions(&m(0.0, 1000.0, 0.0, 500.0), -5.0),
        0.0
    );
    assert_eq!(ios.parent().map(ScrollPhysics::min_fling_velocity), Some(50.0));
    let boxed = BouncingScrollPhysics::new().with_boxed_parent(Box::new(ClampingScrollPhysics::new()));
    assert!(boxed.parent().is_some());
}
