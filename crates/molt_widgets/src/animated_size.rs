//! [`AnimatedSize`], [`AnimatedSwitcher`] and [`AnimatedCrossFade`].

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, Curve, Linear};
use molt_core::{Alignment, BoxConstraints, Clip, Offset, Rect, Size};
use molt_render::{Dirty, LayoutCtx, PaintCtx, RenderObject};

use crate::basic::{ClipRect, Positioned, Stack};
use crate::context::{BuildCx, Callback, owner_of_mut};
use crate::element::ElementId;
use crate::extra::IgnorePointer;
use crate::key::Key;
use crate::owner::BuildOwner;
use crate::semantics::ExcludeSemantics;
use crate::transitions::FadeTransition;
use crate::widget::{Children, IntoWidget, RenderMut, RenderObjectWidget, State, StatefulWidget, Widget};

// ---------------------------------------------------------------------------
// AnimatedSize.

/// Where [`RenderAnimatedSize`] is in Flutter's state machine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnimatedSizeState {
    /// No size adopted yet.
    #[default]
    Start,
    /// The child's size has not changed since the last animation started.
    Stable,
    /// The child's size changed once; animating toward it.
    Changed,
    /// The child's size keeps changing; following it without animating.
    Unstable,
}

/// What the render object asks of its widget's animation controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControllerCommand {
    /// `forward(from: 0)`.
    Restart,
    /// `forward()` unless animating.
    Forward,
    /// `stop()`.
    Stop,
}

/// Animates its size toward its child's size whenever that changes.
/// Flutter's `RenderAnimatedSize`, with its state machine; the animation
/// controller lives in the [`AnimatedSize`] widget's state, which pushes
/// the controller's value here and carries out the commands layout leaves.
#[derive(Debug)]
pub struct RenderAnimatedSize {
    /// Where the child goes while the size differs from the child's.
    pub alignment: Alignment,
    /// How to clip a child larger than the current size.
    pub clip_behavior: Clip,
    curve: Rc<dyn Curve>,
    value: f64,
    animating: bool,
    state: AnimatedSizeState,
    begin: Size,
    end: Size,
    command: Option<ControllerCommand>,
    has_visual_overflow: bool,
    last_size: Size,
}

impl RenderAnimatedSize {
    /// A render object animating with `curve`.
    pub fn new(alignment: Alignment, clip_behavior: Clip, curve: Rc<dyn Curve>) -> Self {
        Self {
            alignment,
            clip_behavior,
            curve,
            value: 0.0,
            animating: false,
            state: AnimatedSizeState::Start,
            begin: Size::ZERO,
            end: Size::ZERO,
            command: None,
            has_visual_overflow: false,
            last_size: Size::ZERO,
        }
    }

    /// The state machine's state.
    pub fn state(&self) -> AnimatedSizeState {
        self.state
    }

    /// The size the animation runs from and to.
    pub fn size_tween(&self) -> (Size, Size) {
        (self.begin, self.end)
    }

    fn animated_size(&self) -> Size {
        let t = self.curve.transform(self.value);
        Size::new(
            self.begin.width + (self.end.width - self.begin.width) * t,
            self.begin.height + (self.end.height - self.begin.height) * t,
        )
    }

    fn restart(&mut self) {
        self.value = 0.0;
        self.command = Some(ControllerCommand::Restart);
    }

    fn forward(&mut self) {
        if !self.animating && self.command != Some(ControllerCommand::Restart) {
            self.command = Some(ControllerCommand::Forward);
        }
    }

    /// Flutter's `_layoutStable`, `_layoutChanged` and `_layoutUnstable`.
    fn step(&mut self, child: Size, current: Size) {
        match self.state {
            AnimatedSizeState::Start => {
                self.begin = child;
                self.end = child;
                self.state = AnimatedSizeState::Stable;
            }
            AnimatedSizeState::Stable => {
                if self.end != child {
                    self.begin = current;
                    self.end = child;
                    self.restart();
                    self.state = AnimatedSizeState::Changed;
                } else if self.value >= 1.0 {
                    self.begin = child;
                    self.end = child;
                } else {
                    self.forward();
                }
            }
            AnimatedSizeState::Changed => {
                if self.end == child {
                    self.state = AnimatedSizeState::Stable;
                    self.forward();
                } else {
                    self.begin = child;
                    self.end = child;
                    self.restart();
                    self.state = AnimatedSizeState::Unstable;
                }
            }
            AnimatedSizeState::Unstable => {
                if self.end == child {
                    self.command = Some(ControllerCommand::Stop);
                    self.state = AnimatedSizeState::Stable;
                } else {
                    self.begin = child;
                    self.end = child;
                    self.restart();
                }
            }
        }
    }
}

impl RenderObject for RenderAnimatedSize {
    fn perform_layout(&mut self, ctx: &mut LayoutCtx<'_>, constraints: BoxConstraints) -> Size {
        self.has_visual_overflow = false;
        let current = self.last_size;
        let Some(child) = ctx.child() else {
            self.command = Some(ControllerCommand::Stop);
            self.state = AnimatedSizeState::Start;
            let size = constraints.smallest();
            self.begin = size;
            self.end = size;
            self.last_size = size;
            return size;
        };
        if constraints.is_tight() {
            self.command = Some(ControllerCommand::Stop);
            self.state = AnimatedSizeState::Start;
            let size = constraints.smallest();
            self.begin = size;
            self.end = size;
            ctx.layout_child(child, constraints);
            ctx.position_child(child, Offset::ZERO);
            self.last_size = size;
            return size;
        }
        let child_size = ctx.layout_child(child, constraints);
        self.step(child_size, current);
        let size = constraints.constrain(self.animated_size());
        let offset = self.alignment.along_offset(Offset::new(
            size.width - child_size.width,
            size.height - child_size.height,
        ));
        ctx.position_child(child, offset);
        self.has_visual_overflow = size.width < self.end.width || size.height < self.end.height;
        self.last_size = size;
        size
    }

    fn paint(&self, ctx: &mut PaintCtx<'_>, offset: Offset) {
        let Some(child) = ctx.child() else {
            return;
        };
        let child_offset = ctx.child_offset(child);
        if self.has_visual_overflow && self.clip_behavior.clips() {
            let bounds = Rect::from_origin_size(offset, ctx.size());
            ctx.canvas().save();
            ctx.canvas().clip_rect(bounds);
            ctx.paint_child(child, offset + child_offset);
            ctx.canvas().restore();
        } else {
            ctx.paint_child(child, offset + child_offset);
        }
    }

    fn paint_clip(&self, size: Size) -> Option<Rect> {
        (self.has_visual_overflow && self.clip_behavior.clips())
            .then(|| Rect::from_origin_size(Offset::ZERO, size))
    }

    fn debug_name(&self) -> &'static str {
        "RenderAnimatedSize"
    }
}

/// Animates its size to its child's size whenever the child's size
/// changes. Flutter's `AnimatedSize`.
#[derive(Clone)]
pub struct AnimatedSize {
    /// How long a resize takes.
    pub duration: Duration,
    /// How long a resize back takes (unused by the state machine, which only
    /// runs forward, as in Flutter).
    pub reverse_duration: Option<Duration>,
    /// The easing of a resize.
    pub curve: Rc<dyn Curve>,
    /// Where the child goes while the sizes differ.
    pub alignment: Alignment,
    /// How to clip a child larger than the current size.
    pub clip_behavior: Clip,
    /// Called when a resize animation completes.
    pub on_end: Option<Callback>,
    /// The child.
    pub child: Option<Widget>,
}

impl fmt::Debug for AnimatedSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimatedSize")
            .field("duration", &self.duration)
            .field("alignment", &self.alignment)
            .finish_non_exhaustive()
    }
}

impl AnimatedSize {
    /// A linear, centered, hard-edge clipping animated size taking
    /// `duration`.
    pub fn new(duration: Duration) -> Self {
        Self {
            duration,
            reverse_duration: None,
            curve: Rc::new(Linear),
            alignment: Alignment::CENTER,
            clip_behavior: Clip::HardEdge,
            on_end: None,
            child: None,
        }
    }

    /// Sets the curve.
    #[must_use]
    pub fn curve(mut self, curve: impl Curve + 'static) -> Self {
        self.curve = Rc::new(curve);
        self
    }

    /// Sets the alignment.
    #[must_use]
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// Sets the end callback.
    #[must_use]
    pub fn on_end(mut self, f: impl Fn(&mut crate::EventCx<'_>) + 'static) -> Self {
        self.on_end = Some(Rc::new(f));
        self
    }

    /// Sets the child.
    #[must_use]
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }
}

/// The state of an [`AnimatedSize`]: its controller.
#[derive(Debug)]
pub struct AnimatedSizeWidgetState {
    controller: AnimationController,
}

impl StatefulWidget for AnimatedSize {
    type State = AnimatedSizeWidgetState;

    fn create_state(&self) -> AnimatedSizeWidgetState {
        AnimatedSizeWidgetState {
            controller: AnimationController::new(self.duration)
                .with_reverse_duration(self.reverse_duration.unwrap_or(self.duration)),
        }
    }
}

impl State<AnimatedSize> for AnimatedSizeWidgetState {
    fn init_state(&mut self, _widget: &AnimatedSize, cx: &mut BuildCx<'_>) {
        let element = cx.element();
        owner_of_mut(cx).add_after_layout_hook(element, animated_size_after_layout);
    }

    fn did_update_widget(&mut self, old: &AnimatedSize, new: &AnimatedSize) {
        if old.duration != new.duration || old.reverse_duration != new.reverse_duration {
            let controller = std::mem::replace(&mut self.controller, AnimationController::new(new.duration));
            self.controller = controller
                .with_duration(new.duration)
                .with_reverse_duration(new.reverse_duration.unwrap_or(new.duration));
        }
    }

    fn on_tick(&mut self, widget: &AnimatedSize, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let result = self.controller.tick(elapsed);
        let value = self.controller.value();
        let animating = self.controller.is_animating();
        let element = cx.element();
        let owner = owner_of_mut(cx);
        if let Some(id) = owner.render_object_of(element) {
            owner.render.update_with::<RenderAnimatedSize>(id, |r| {
                r.animating = animating;
                if r.value == value {
                    Dirty::None
                } else {
                    r.value = value;
                    Dirty::Layout
                }
            });
        }
        if !result.animating {
            owner.stop_ticker(element);
            if self.controller.is_completed()
                && let Some(on_end) = widget.on_end.clone()
            {
                owner.add_post_build_callback(move |cx| on_end(cx));
            }
        }
    }

    fn build(&mut self, widget: &AnimatedSize, _cx: &mut BuildCx<'_>) -> Widget {
        AnimatedSizeRender {
            alignment: widget.alignment,
            clip_behavior: widget.clip_behavior,
            curve: Rc::clone(&widget.curve),
            child: widget.child.clone(),
        }
        .into_widget()
    }
}

/// After layout: carries out the command the render object left.
fn animated_size_after_layout(owner: &mut BuildOwner, element: ElementId) -> bool {
    let Some(id) = owner.render_object_of(element) else {
        return false;
    };
    let mut command = None;
    owner.render.update_with::<RenderAnimatedSize>(id, |r| {
        command = r.command.take();
        Dirty::None
    });
    let Some(command) = command else {
        return false;
    };
    let animating = owner
        .with_state_mut::<AnimatedSizeWidgetState, _>(element, |s| {
            match command {
                ControllerCommand::Restart => {
                    s.controller.forward(Some(0.0));
                }
                ControllerCommand::Forward => {
                    if !s.controller.is_animating() {
                        s.controller.forward(None);
                    }
                }
                ControllerCommand::Stop => s.controller.stop(),
            }
            s.controller.is_animating()
        })
        .unwrap_or(false);
    owner.render.update_with::<RenderAnimatedSize>(id, |r| {
        r.animating = animating;
        Dirty::None
    });
    if animating {
        owner.start_ticker(element);
    }
    false
}

#[derive(Debug)]
struct AnimatedSizeRender {
    alignment: Alignment,
    clip_behavior: Clip,
    curve: Rc<dyn Curve>,
    child: Option<Widget>,
}

impl RenderObjectWidget for AnimatedSizeRender {
    type Render = RenderAnimatedSize;

    fn create_render_object(&self, _cx: &mut BuildCx<'_>) -> RenderAnimatedSize {
        RenderAnimatedSize::new(self.alignment, self.clip_behavior, Rc::clone(&self.curve))
    }

    fn update_render_object(&self, _cx: &mut BuildCx<'_>, render: &mut RenderMut<'_, RenderAnimatedSize>) {
        render.layout_if(
            |r| {
                r.alignment != self.alignment
                    || r.clip_behavior != self.clip_behavior
                    || !Rc::ptr_eq(&r.curve, &self.curve)
            },
            |r| {
                r.alignment = self.alignment;
                r.clip_behavior = self.clip_behavior;
                r.curve = Rc::clone(&self.curve);
            },
        );
    }

    fn children(&self) -> Children<'_> {
        Children::from_option(self.child.as_ref())
    }
}

// ---------------------------------------------------------------------------
// AnimatedSwitcher.

/// Wraps a child of an [`AnimatedSwitcher`] for its animation value.
pub type SwitcherTransitionBuilder = Rc<dyn Fn(&mut BuildCx<'_>, f64, Widget) -> Widget>;

/// Cross-fades from its old child to a new one whenever the child changes
/// (a different type or key, per [`Widget::can_update`]). Flutter's
/// `AnimatedSwitcher` with its default layout: the outgoing children under
/// the current one in a centered [`Stack`].
#[derive(Clone)]
pub struct AnimatedSwitcher {
    /// How long a new child takes to come in.
    pub duration: Duration,
    /// How long an old child takes to go out. Defaults to `duration`.
    pub reverse_duration: Option<Duration>,
    /// The easing of an incoming child.
    pub switch_in_curve: Rc<dyn Curve>,
    /// The easing of an outgoing child.
    pub switch_out_curve: Rc<dyn Curve>,
    /// Wraps each child for its animation value; a [`FadeTransition`] by
    /// default. Must return the same structure for every value.
    pub transition_builder: SwitcherTransitionBuilder,
    /// The current child.
    pub child: Option<Widget>,
}

impl fmt::Debug for AnimatedSwitcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimatedSwitcher")
            .field("duration", &self.duration)
            .field("child", &self.child)
            .finish_non_exhaustive()
    }
}

impl AnimatedSwitcher {
    /// A linear fading switcher taking `duration`.
    pub fn new(duration: Duration) -> Self {
        Self {
            duration,
            reverse_duration: None,
            switch_in_curve: Rc::new(Linear),
            switch_out_curve: Rc::new(Linear),
            transition_builder: Rc::new(|_, value, child| {
                FadeTransition::new(value).child(child).into_widget()
            }),
            child: None,
        }
    }

    /// Sets the child.
    #[must_use]
    pub fn child<M>(mut self, child: impl IntoWidget<M>) -> Self {
        self.child = Some(child.into_widget());
        self
    }

    /// Sets the transition.
    #[must_use]
    pub fn transition_builder(
        mut self,
        f: impl Fn(&mut BuildCx<'_>, f64, Widget) -> Widget + 'static,
    ) -> Self {
        self.transition_builder = Rc::new(f);
        self
    }

    /// Sets the curves.
    #[must_use]
    pub fn curves(mut self, switch_in: impl Curve + 'static, switch_out: impl Curve + 'static) -> Self {
        self.switch_in_curve = Rc::new(switch_in);
        self.switch_out_curve = Rc::new(switch_out);
        self
    }

    fn controller(&self) -> AnimationController {
        AnimationController::new(self.duration)
            .with_reverse_duration(self.reverse_duration.unwrap_or(self.duration))
    }
}

#[derive(Debug)]
struct SwitcherEntry {
    serial: u64,
    child: Widget,
    controller: AnimationController,
    outgoing: bool,
}

/// The state of an [`AnimatedSwitcher`]: its current and outgoing
/// children.
#[derive(Debug, Default)]
pub struct AnimatedSwitcherState {
    entries: Vec<SwitcherEntry>,
    next_serial: u64,
}

impl AnimatedSwitcherState {
    /// How many children are shown (the current one and those going out).
    pub fn child_count(&self) -> usize {
        self.entries.len()
    }

    fn add(&mut self, widget: &AnimatedSwitcher, child: Widget, animate: bool) {
        let mut controller = widget.controller();
        if animate {
            controller.forward(Some(0.0));
        } else {
            controller.set_value(1.0);
        }
        self.entries.push(SwitcherEntry {
            serial: self.next_serial,
            child,
            controller,
            outgoing: false,
        });
        self.next_serial += 1;
    }
}

impl StatefulWidget for AnimatedSwitcher {
    type State = AnimatedSwitcherState;

    fn create_state(&self) -> AnimatedSwitcherState {
        AnimatedSwitcherState::default()
    }
}

impl State<AnimatedSwitcher> for AnimatedSwitcherState {
    fn init_state(&mut self, widget: &AnimatedSwitcher, _cx: &mut BuildCx<'_>) {
        if let Some(child) = &widget.child {
            self.add(widget, child.clone(), false);
        }
    }

    fn did_update_widget_with_cx(
        &mut self,
        _old: &AnimatedSwitcher,
        new: &AnimatedSwitcher,
        cx: &mut BuildCx<'_>,
    ) {
        let current = self.entries.iter_mut().rev().find(|e| !e.outgoing);
        match (current, &new.child) {
            (Some(entry), Some(child)) if Widget::can_update(&entry.child, child) => {
                entry.child = child.clone();
                return;
            }
            (None, None) => return,
            (Some(entry), _) => {
                entry.outgoing = true;
                entry.controller.reverse(None);
            }
            (None, Some(_)) => {}
        }
        if let Some(child) = &new.child {
            self.add(new, child.clone(), true);
        }
        cx.start_ticker();
    }

    fn on_tick(&mut self, _widget: &AnimatedSwitcher, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let mut animating = false;
        for entry in &mut self.entries {
            if entry.controller.is_animating() {
                animating |= entry.controller.tick(elapsed).animating;
            }
        }
        self.entries
            .retain(|e| !(e.outgoing && e.controller.is_dismissed()));
        cx.mark_needs_build();
        if !animating {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &AnimatedSwitcher, cx: &mut BuildCx<'_>) -> Widget {
        let children: Vec<Widget> = self
            .entries
            .iter()
            .map(|e| {
                let curve = if e.outgoing {
                    &widget.switch_out_curve
                } else {
                    &widget.switch_in_curve
                };
                let value = curve.transform(e.controller.value());
                (widget.transition_builder)(cx, value, e.child.clone()).with_key(Key::value(e.serial))
            })
            .collect();
        Stack::new(children).alignment(Alignment::CENTER).into_widget()
    }
}

// ---------------------------------------------------------------------------
// AnimatedCrossFade.

/// Which child an [`AnimatedCrossFade`] shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CrossFadeState {
    /// The first child.
    ShowFirst,
    /// The second child.
    ShowSecond,
}

/// Cross-fades between two children and animates its size between theirs.
/// Flutter's `AnimatedCrossFade` with its default layout.
#[derive(Clone)]
pub struct AnimatedCrossFade {
    /// The child shown for [`CrossFadeState::ShowFirst`].
    pub first_child: Widget,
    /// The child shown for [`CrossFadeState::ShowSecond`].
    pub second_child: Widget,
    /// Which child to show.
    pub cross_fade_state: CrossFadeState,
    /// How long a fade takes.
    pub duration: Duration,
    /// How long a fade back takes. Defaults to `duration`.
    pub reverse_duration: Option<Duration>,
    /// The fade curve of the first child.
    pub first_curve: Rc<dyn Curve>,
    /// The fade curve of the second child.
    pub second_curve: Rc<dyn Curve>,
    /// The size animation curve.
    pub size_curve: Rc<dyn Curve>,
    /// Where the children go while the size animates.
    pub alignment: Alignment,
}

impl fmt::Debug for AnimatedCrossFade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimatedCrossFade")
            .field("cross_fade_state", &self.cross_fade_state)
            .field("duration", &self.duration)
            .finish_non_exhaustive()
    }
}

impl AnimatedCrossFade {
    /// A linear cross fade taking `duration`, aligned top-left as in
    /// Flutter.
    pub fn new<M1, M2>(
        first_child: impl IntoWidget<M1>,
        second_child: impl IntoWidget<M2>,
        cross_fade_state: CrossFadeState,
        duration: Duration,
    ) -> Self {
        Self {
            first_child: first_child.into_widget(),
            second_child: second_child.into_widget(),
            cross_fade_state,
            duration,
            reverse_duration: None,
            first_curve: Rc::new(Linear),
            second_curve: Rc::new(Linear),
            size_curve: Rc::new(Linear),
            alignment: Alignment::TOP_LEFT,
        }
    }
}

/// The state of an [`AnimatedCrossFade`]: its controller.
#[derive(Debug)]
pub struct AnimatedCrossFadeState {
    controller: AnimationController,
}

impl AnimatedCrossFadeState {
    /// The controller value: 0 shows the first child, 1 the second.
    pub fn value(&self) -> f64 {
        self.controller.value()
    }
}

impl StatefulWidget for AnimatedCrossFade {
    type State = AnimatedCrossFadeState;

    fn create_state(&self) -> AnimatedCrossFadeState {
        let mut controller = AnimationController::new(self.duration)
            .with_reverse_duration(self.reverse_duration.unwrap_or(self.duration));
        if self.cross_fade_state == CrossFadeState::ShowSecond {
            controller.set_value(1.0);
        }
        AnimatedCrossFadeState { controller }
    }
}

const FIRST_KEY: CrossFadeState = CrossFadeState::ShowFirst;
const SECOND_KEY: CrossFadeState = CrossFadeState::ShowSecond;

impl State<AnimatedCrossFade> for AnimatedCrossFadeState {
    fn did_update_widget_with_cx(
        &mut self,
        old: &AnimatedCrossFade,
        new: &AnimatedCrossFade,
        cx: &mut BuildCx<'_>,
    ) {
        if old.cross_fade_state != new.cross_fade_state {
            match new.cross_fade_state {
                CrossFadeState::ShowFirst => self.controller.reverse(None),
                CrossFadeState::ShowSecond => self.controller.forward(None),
            };
            cx.start_ticker();
        }
    }

    fn on_tick(&mut self, _widget: &AnimatedCrossFade, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let result = self.controller.tick(elapsed);
        if result.changed || result.status_changed.is_some() {
            cx.mark_needs_build();
        }
        if !result.animating {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &AnimatedCrossFade, _cx: &mut BuildCx<'_>) -> Widget {
        let t = self.controller.value();
        let first_opacity = 1.0 - widget.first_curve.transform(t);
        let second_opacity = widget.second_curve.transform(t);
        let forwards = matches!(
            self.controller.status(),
            molt_animation::AnimationStatus::Completed | molt_animation::AnimationStatus::Forward
        );
        let (top_key, top, top_opacity, bottom_key, bottom, bottom_opacity) = if forwards {
            (
                SECOND_KEY,
                &widget.second_child,
                second_opacity,
                FIRST_KEY,
                &widget.first_child,
                first_opacity,
            )
        } else {
            (
                FIRST_KEY,
                &widget.first_child,
                first_opacity,
                SECOND_KEY,
                &widget.second_child,
                second_opacity,
            )
        };
        let wrap = |child: &Widget, opacity: f64, hidden: bool| {
            ExcludeSemantics::new(
                IgnorePointer {
                    ignoring: hidden,
                    child: Some(FadeTransition::new(opacity).child(child.clone()).into_widget()),
                }
                .into_widget(),
            )
            .excluding(hidden)
        };
        let bottom = Positioned::new(wrap(bottom, bottom_opacity, true))
            .left(0.0)
            .top(0.0)
            .right(0.0)
            .with_key(Key::value(bottom_key));
        let top = Positioned::new(wrap(top, top_opacity, false)).with_key(Key::value(top_key));
        let mut stack = Stack::new(vec![bottom, top]);
        stack.clip_behavior = Clip::None;
        let size = AnimatedSize {
            curve: Rc::clone(&widget.size_curve),
            alignment: widget.alignment,
            reverse_duration: widget.reverse_duration,
            ..AnimatedSize::new(widget.duration)
        }
        .child(stack);
        ClipRect::new().child(size).into_widget()
    }
}
