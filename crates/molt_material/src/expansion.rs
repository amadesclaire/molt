//! Flutter's `ExpansionTile`, Material 3.

use std::fmt;
use std::rc::Rc;
use std::time::Duration;

use molt_animation::{AnimationController, Curve, curves};
use molt_core::{Affine, Alignment, CrossAxisAlignment, MainAxisSize, Offset};
use molt_widgets::{
    Align, BuildCx, ClipRect, Column, EventCx, IntoWidget, State, StatefulWidget, Transform, ValueCallback,
    Widget,
};

use crate::icons::{Icon, Icons};
use crate::list_tile::ListTile;

/// How long an expansion tile takes to open or close, Flutter's
/// `_kExpand`.
pub const EXPANSION_DURATION: Duration = Duration::from_millis(200);

/// A list tile that shows or hides its children when tapped, with a
/// chevron that turns over. Flutter's `ExpansionTile`: the children's
/// height grows along ease in over 200 ms.
#[derive(Clone)]
pub struct ExpansionTile {
    /// The title, usually a `Text`.
    pub title: Widget,
    /// Below the title.
    pub subtitle: Option<Widget>,
    /// Before the title.
    pub leading: Option<Widget>,
    /// Shown when expanded.
    pub children: Vec<Widget>,
    /// Whether it starts expanded.
    pub initially_expanded: bool,
    /// Called with the new state when tapped.
    pub on_expansion_changed: Option<ValueCallback<bool>>,
}

impl fmt::Debug for ExpansionTile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExpansionTile")
            .field("title", &self.title)
            .field("children", &self.children.len())
            .finish_non_exhaustive()
    }
}

impl ExpansionTile {
    /// A tile titled `title` revealing `children`.
    pub fn new<M>(title: impl IntoWidget<M>, children: impl IntoIterator<Item = Widget>) -> Self {
        Self {
            title: title.into_widget(),
            subtitle: None,
            leading: None,
            children: children.into_iter().collect(),
            initially_expanded: false,
            on_expansion_changed: None,
        }
    }

    /// Starts expanded.
    #[must_use]
    pub fn initially_expanded(mut self, expanded: bool) -> Self {
        self.initially_expanded = expanded;
        self
    }

    /// Sets the leading widget.
    #[must_use]
    pub fn leading<M>(mut self, leading: impl IntoWidget<M>) -> Self {
        self.leading = Some(leading.into_widget());
        self
    }

    /// Sets the change callback.
    #[must_use]
    pub fn on_expansion_changed(mut self, f: impl Fn(&mut EventCx<'_>, bool) + 'static) -> Self {
        self.on_expansion_changed = Some(Rc::new(f));
        self
    }
}

/// The state of an [`ExpansionTile`].
pub struct ExpansionTileState {
    expanded: bool,
    controller: AnimationController,
}

impl fmt::Debug for ExpansionTileState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExpansionTileState")
            .field("expanded", &self.expanded)
            .field("value", &self.controller.value())
            .finish()
    }
}

impl ExpansionTileState {
    /// Whether the tile is expanded (or expanding).
    pub fn is_expanded(&self) -> bool {
        self.expanded
    }

    /// The animation value, 0 closed to 1 open.
    pub fn value(&self) -> f64 {
        self.controller.value()
    }
}

impl StatefulWidget for ExpansionTile {
    type State = ExpansionTileState;

    fn create_state(&self) -> ExpansionTileState {
        ExpansionTileState {
            expanded: self.initially_expanded,
            controller: AnimationController::new(EXPANSION_DURATION).with_value(if self.initially_expanded {
                1.0
            } else {
                0.0
            }),
        }
    }
}

impl State<ExpansionTile> for ExpansionTileState {
    fn on_tick(&mut self, _widget: &ExpansionTile, cx: &mut BuildCx<'_>, elapsed: Duration) {
        let r = self.controller.tick(elapsed);
        if r.changed {
            cx.mark_needs_build();
        }
        if !r.animating {
            cx.stop_ticker();
        }
    }

    fn build(&mut self, widget: &ExpansionTile, cx: &mut BuildCx<'_>) -> Widget {
        let t = self.controller.value();
        let handle = cx.handle::<ExpansionTileState>();
        let on_changed = widget.on_expansion_changed.clone();
        // The chevron turns half a turn about its 24 x 24 box's center.
        let turn = Affine::translate(Offset::new(12.0, 12.0))
            * Affine::rotate(std::f64::consts::PI * t)
            * Affine::translate(Offset::new(-12.0, -12.0));
        let chevron = Transform::new(turn).child(Icon::new(Icons::chevron_down()));
        let mut tile = ListTile::new()
            .title(widget.title.clone())
            .trailing(chevron)
            .on_tap(move |cx| {
                let mut now = false;
                handle.set_state(cx, |s| {
                    s.expanded = !s.expanded;
                    now = s.expanded;
                    if now {
                        s.controller.forward(None);
                    } else {
                        s.controller.reverse(None);
                    }
                });
                handle.start_ticker(cx);
                if let Some(f) = &on_changed {
                    f(cx, now);
                }
            });
        if let Some(subtitle) = &widget.subtitle {
            tile = tile.subtitle(subtitle.clone());
        }
        if let Some(leading) = &widget.leading {
            tile = tile.leading(leading.clone());
        }
        let mut children = vec![tile.into_widget()];
        if t > 0.0 {
            children.push(
                ClipRect {
                    clip_behavior: molt_core::Clip::HardEdge,
                    child: Some(
                        Align::new(Alignment::TOP_CENTER)
                            .factors(None, Some(curves::EASE_IN.transform(t)))
                            .child(
                                Column::new(widget.children.clone())
                                    .main_axis_size(MainAxisSize::Min)
                                    .cross_axis_alignment(CrossAxisAlignment::Stretch),
                            )
                            .into_widget(),
                    ),
                }
                .into_widget(),
            );
        }
        Column::new(children)
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Stretch)
            .into_widget()
    }
}
