//! Ticker deadlines: `State::next_tick_after` and
//! `BuildOwner::next_ticker_deadline`, and the caret blink using them.

use std::time::Duration;

use super::editable::{Field, LINUX};
use super::{Log, new_log, push, take};
use crate::testing::WidgetTester;
use crate::{BuildCx, Column, IntoWidget, SizedBox, State, StatefulWidget, Widget};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A ticker that wants every frame (the default) and logs its ticks.
#[derive(Clone)]
struct Periodic {
    name: &'static str,
    log: Log,
}

struct PeriodicState;

impl StatefulWidget for Periodic {
    type State = PeriodicState;

    fn create_state(&self) -> PeriodicState {
        PeriodicState
    }
}

impl State<Periodic> for PeriodicState {
    fn init_state(&mut self, _w: &Periodic, cx: &mut BuildCx<'_>) {
        cx.start_ticker();
    }

    fn on_tick(&mut self, w: &Periodic, _cx: &mut BuildCx<'_>, elapsed: Duration) {
        push(&w.log, format!("{} {}", w.name, elapsed.as_millis()));
    }

    fn build(&mut self, _w: &Periodic, _cx: &mut BuildCx<'_>) -> Widget {
        SizedBox::shrink().into_widget()
    }
}

/// A ticker that asks for a tick at every multiple of `period`.
#[derive(Clone)]
struct Timed {
    period: Duration,
    log: Log,
}

struct TimedState {
    period: Duration,
}

impl StatefulWidget for Timed {
    type State = TimedState;

    fn create_state(&self) -> TimedState {
        TimedState { period: self.period }
    }
}

impl State<Timed> for TimedState {
    fn init_state(&mut self, _w: &Timed, cx: &mut BuildCx<'_>) {
        cx.start_ticker();
    }

    fn on_tick(&mut self, w: &Timed, _cx: &mut BuildCx<'_>, elapsed: Duration) {
        push(&w.log, format!("timed {}", elapsed.as_millis()));
    }

    fn next_tick_after(&self, elapsed: Duration) -> Option<Duration> {
        let period = self.period.as_nanos();
        let left = period - elapsed.as_nanos() % period;
        Some(Duration::from_nanos(u64::try_from(left).unwrap()))
    }

    fn build(&mut self, _w: &Timed, _cx: &mut BuildCx<'_>) -> Widget {
        SizedBox::shrink().into_widget()
    }
}

#[test]
fn no_tickers_means_no_deadline() {
    let mut t = WidgetTester::new();
    t.pump_widget(SizedBox::shrink()).unwrap();
    assert!(!t.owner().has_active_tickers());
    assert_eq!(t.owner().next_ticker_deadline(), None);
}

#[test]
fn a_timed_ticker_reports_its_deadline_after_its_first_tick() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_duration(ms(1000)).unwrap();
    t.pump_widget(Timed {
        period: ms(300),
        log: log.clone(),
    })
    .unwrap();
    // Started but not ticked yet: it wants the next frame.
    assert!(t.owner().has_active_tickers());
    assert_eq!(t.owner().next_ticker_deadline(), None);
    t.pump_duration(ms(16)).unwrap();
    assert_eq!(take(&log), ["timed 0"]);
    // First tick at 1016 ms, elapsed 0: next at 1316 ms.
    assert_eq!(t.owner().next_ticker_deadline(), Some(ms(1316)));
    // An early tick is delivered and harmless, and keeps the deadline.
    t.pump_duration(ms(100)).unwrap();
    assert_eq!(take(&log), ["timed 100"]);
    assert_eq!(t.owner().next_ticker_deadline(), Some(ms(1316)));
    t.pump_duration(ms(250)).unwrap();
    assert_eq!(take(&log), ["timed 350"]);
    assert_eq!(t.owner().next_ticker_deadline(), Some(ms(1616)));
}

#[test]
fn any_every_frame_ticker_hides_the_deadline() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Column::new([
        Timed {
            period: ms(300),
            log: log.clone(),
        }
        .into_widget(),
        Periodic {
            name: "frame",
            log: log.clone(),
        }
        .into_widget(),
    ]))
    .unwrap();
    t.pump_duration(ms(16)).unwrap();
    assert_eq!(take(&log), ["timed 0", "frame 0"]);
    assert_eq!(t.owner().next_ticker_deadline(), None);
    assert!(t.owner().has_active_tickers());
}

#[test]
fn the_earliest_deadline_wins() {
    let log = new_log();
    let mut t = WidgetTester::new();
    t.pump_widget(Column::new([
        Timed {
            period: ms(300),
            log: log.clone(),
        }
        .into_widget(),
        Timed {
            period: ms(120),
            log: log.clone(),
        }
        .into_widget(),
    ]))
    .unwrap();
    t.pump().unwrap();
    assert_eq!(t.owner().next_ticker_deadline(), Some(ms(120)));
}

#[test]
fn a_focused_caret_asks_only_for_the_next_blink_flip() {
    let mut f = Field::new(LINUX, 300.0, "abc", |e| e);
    assert!(f.t.owner().has_active_tickers());
    // The blink restarted when the field got focus; its first tick sets a
    // deadline half a period later.
    f.t.pump().unwrap();
    let start = f.t.now();
    assert_eq!(f.t.owner().next_ticker_deadline(), Some(start + ms(500)));
    assert!(f.render().show_cursor());
    // Early frames (something else asked for them) change nothing.
    f.t.pump_duration(ms(100)).unwrap();
    assert!(f.render().show_cursor());
    assert_eq!(f.t.owner().next_ticker_deadline(), Some(start + ms(500)));
    // At the deadline the caret flips and the next flip is asked for.
    f.t.pump_duration(ms(400)).unwrap();
    assert!(!f.render().show_cursor());
    assert_eq!(f.t.owner().next_ticker_deadline(), Some(start + ms(1000)));
    // A late frame still lands on the right phase.
    f.t.pump_duration(ms(700)).unwrap();
    assert!(f.render().show_cursor(), "1200 ms in: on");
    assert_eq!(f.t.owner().next_ticker_deadline(), Some(start + ms(1500)));
    // Typing restarts the blink: every frame until its first tick.
    let key = crate::LogicalKey::Character("d".into());
    f.t.send_key_event(crate::KeyEvent::down(key.clone()));
    f.t.send_key_event(crate::KeyEvent::up(key));
    assert_eq!(f.t.owner().next_ticker_deadline(), None);
    f.t.pump().unwrap();
    let restart = f.t.now();
    assert_eq!(f.t.owner().next_ticker_deadline(), Some(restart + ms(500)));
}
