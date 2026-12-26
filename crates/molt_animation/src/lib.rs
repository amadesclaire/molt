//! Animation for molt: a port of Flutter's `animation` and `physics` libraries.
//!
//! Everything here is a plain value. There is no scheduler, no listener and no
//! shared state: the owner of an [`AnimationController`] calls
//! [`tick`](AnimationController::tick) with the frame time and reads the
//! returned [`TickResult`].
//!
//! - [`Curve`] and the presets in [`curves`]: easing.
//! - [`Lerp`], [`Tween`], [`Animatable`] and friends: map an animation value to
//!   other types.
//! - [`Simulation`] and its implementations: springs, friction and gravity.
//! - [`AnimationController`], [`AnimationStatus`] and [`CurvedAnimation`].
//!
//! Times passed to simulations are `f64` seconds, as in Flutter. Frame times
//! passed to the controller are [`std::time::Duration`]s.

mod controller;
mod curve;
mod curved;
pub mod curves;
mod friction;
mod gravity;
mod lerp;
mod simulation;
mod spring;
mod status;
mod tween;
mod util;

pub use controller::{AnimationController, FLING_TOLERANCE, TickResult, default_fling_spring};
pub use curve::{
    BounceInCurve, BounceInOutCurve, BounceOutCurve, Cubic, Curve, DecelerateCurve, ElasticInCurve,
    ElasticInOutCurve, ElasticOutCurve, FlippedCurve, Interval, Linear, SawTooth, ThreePointCubic, Threshold,
};
pub use curved::{CurvedAnimation, CurvedValue};
pub use friction::{BoundedFrictionSimulation, FrictionSimulation};
pub use gravity::GravitySimulation;
pub use lerp::Lerp;
pub use simulation::{ClampedSimulation, Simulation, Tolerance};
pub use spring::{ScrollSpringSimulation, SpringDescription, SpringSimulation, SpringType};
pub use status::AnimationStatus;
pub use tween::{
    Animatable, AnimationValue, Chained, ConstantTween, CurveTween, IntTween, ReverseTween, StepTween, Tween,
    TweenSequence, TweenSequenceError, TweenSequenceItem,
};
