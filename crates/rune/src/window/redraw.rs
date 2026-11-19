//! When each window's next frame is asked for, and painted. A frame a window asks for while it
//! paints is asked for at the end of the loop's turn (`Windows::about_to_wait`); on Windows a
//! window whose asked-for paint the system keeps putting off is painted there.
//!
//! Windows makes up a `WM_PAINT` for one window at a time, the top one first, and winit ends its
//! message pass after each paint. A window in front that asks again inside its paint, or from a
//! timer or a wake each turn, is painted every turn, and one behind it, its frame asked for by
//! the same stream event, waited until the front one rested: a second and a half after a short
//! reply, the whole reply while one streams.

use crate::time::Instant;
use std::time::Duration;

/// How long a window's asked-for paint may wait while the loop turns before the loop paints it
/// itself: about a frame.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) const STARVE: Duration = Duration::from_millis(16);

/// One window's next frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Redraw {
    /// No frame is on its way, and none is wanted.
    Idle,
    /// The system was asked for a paint at `at`, which hasn't come yet.
    Asked { at: Instant },
    /// The window paints, and nothing has asked for another frame since it started.
    Painting,
    /// The window paints, and wants the next frame.
    PaintingAgain,
    /// The window painted and wants the next frame, which the turn's end asks for.
    Wants,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum RedrawEvent {
    /// Something asks for a frame: an input, a wake, a timer, the frame that just drew.
    Ask(Instant),
    /// A paint starts.
    Paint,
    /// The paint ends.
    Painted,
    /// The loop's turn ends. `paints`: the window is on screen, and Windows puts its paint off
    /// behind the others'.
    TurnEnds { now: Instant, paints: bool },
}

/// What the window does for a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RedrawEffect {
    None,
    /// `Window::request_redraw`.
    Request,
    /// Paint now, and drop the system's paint still on its way.
    PaintNow,
}

impl Redraw {
    pub(super) fn step(self, event: RedrawEvent) -> (Redraw, RedrawEffect) {
        use {Redraw::*, RedrawEffect as E, RedrawEvent::*};
        match (self, event) {
            // Asked inside the paint: winit would ask the system again before the paint returns.
            (Painting | PaintingAgain, Ask(_)) => (PaintingAgain, E::None),
            // The first ask's time is how long it has waited.
            (Asked { at }, Ask(_)) => (Asked { at }, E::Request),
            (Idle | Wants, Ask(now)) => (Asked { at: now }, E::Request),
            (_, Paint) => (Painting, E::None),
            (Painting, Painted) => (Idle, E::None),
            (PaintingAgain, Painted) => (Wants, E::None),
            (state, Painted) => (state, E::None),
            (Wants, TurnEnds { now, .. }) => (Asked { at: now }, E::Request),
            (Asked { at }, TurnEnds { now, paints: true }) if now >= at + STARVE => (Painting, E::PaintNow),
            (state, TurnEnds { .. }) => (state, E::None),
        }
    }
}
/// How long a Windows window keeps presenting every refresh after its last change. With G-SYNC
/// or FreeSync in windowed mode the display refreshes when the foreground window presents, so a
/// hover's lone presents swing the refresh rate, and many panels' brightness with it (Hex #689).
/// A steady run at the display's rate, then rest, changes the rate once per interaction. Only the
/// focused window holds it: the display follows the foreground window, and a window behind that
/// presented every refresh would take frames from the others for nothing.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) const STEADY: Duration = Duration::from_secs(1);

/// A window's steady run (`STEADY`). Only a Windows window holds one; it is compiled everywhere so its tests run on
/// any host.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Steady {
    /// No run: the window rests when its frames stop changing.
    Rest,
    /// Presenting every refresh until `until`.
    Hold { until: Instant },
    /// The run alone asked for the frame now drawing, which changes nothing unless it draws
    /// something new.
    HeldFrame { until: Instant },
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Clone, Copy, Debug)]
pub(super) enum SteadyEvent {
    /// A frame drew: `changed` when it showed something new, `by_timer` when only a timer asked for it with nothing
    /// animating (a loop's step, a poll's update), `focused` when the window has focus.
    Drew { changed: bool, by_timer: bool, focused: bool, now: Instant },
    /// The window rests after the frame: the run asks for the next one if it lasts.
    Rests { now: Instant },
    /// The window lost focus or hid.
    Ends,
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
impl SteadyEvent {
    /// The frame that drew: TIMER_ONLY when only a timer asked for it (a loop's step, a poll), ANIMATING when
    /// something moves in it (a fade, a spring); only both together make it a timer's lone frame.
    pub(super) fn drew(changed: bool, timer_only: bool, animating: bool, focused: bool, now: Instant) -> SteadyEvent {
        SteadyEvent::Drew { changed, by_timer: timer_only && !animating, focused, now }
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
impl Steady {
    /// The next state, and whether the window asks for another frame.
    pub(super) fn step(self, event: SteadyEvent) -> (Steady, bool) {
        use {Steady::*, SteadyEvent::*};
        match (self, event) {
            (_, Ends) | (_, Drew { focused: false, .. }) => (Rest, false),
            // A timer's lone frame neither starts nor renews the run. A spinner's steps, many a second, held it for as
            // long as agents worked, and every frame the run asked for after a step drew the same
            // picture, which a window off macOS doesn't present (`ON_DEMAND`): it was built for nothing, and the
            // two took a core of his laptop (yaaihh N-1048). A run a pointer, key or fade began still holds.
            (HeldFrame { until }, Drew { changed: false, .. } | Drew { by_timer: true, .. }) => (Hold { until }, false),
            (state, Drew { by_timer: true, .. }) => (state, false),
            (_, Drew { changed: true, now, .. }) => (Hold { until: now + STEADY }, false),
            (state, Drew { .. }) => (state, false),
            (Hold { until } | HeldFrame { until }, Rests { now }) if now < until => (HeldFrame { until }, true),
            (_, Rests { .. }) => (Rest, false),
        }
    }

    /// The frame now drawing was asked for by the run alone.
    pub(super) fn held_frame(self) -> bool { matches!(self, Steady::HeldFrame { .. }) }
}

#[cfg(test)]
mod steady_tests {
    use super::*;

    #[allow(non_snake_case)]
    fn MS(n: u64) -> Duration { Duration::from_millis(n) }

    /// A spinner's steps alone, as in his window while agents work (yaaihh N-1048): each is a timer's lone frame
    /// that draws something new, and none starts the run, so nothing asks for a frame after it.
    #[test]
    fn a_loops_steps_start_no_steady_run_and_ask_for_no_frame_after_them() {
        let t0 = Instant::now();
        let mut steady = Steady::Rest;
        for i in 0..20 {
            let now = t0 + MS(100 * i);
            let (next, asked) = steady.step(SteadyEvent::drew(true, true, false, true, now));
            assert_eq!((next, asked), (Steady::Rest, false), "step {i} starts no run");
            let (next, again) = next.step(SteadyEvent::Rests { now });
            assert_eq!((next, again), (Steady::Rest, false), "and asks for no second frame of the same picture");
            steady = next;
        }
    }

    /// A pointer's frame starts the run as before; a loop's step inside it does not move its end.
    #[test]
    fn a_hover_starts_the_run_and_a_step_inside_it_does_not_renew_it() {
        let t0 = Instant::now();
        let (held, asked) = Steady::Rest.step(SteadyEvent::drew(true, false, false, true, t0));
        assert_eq!((held, asked), (Steady::Hold { until: t0 + STEADY }, false), "the hover's frame starts the run");
        let (held, again) = held.step(SteadyEvent::Rests { now: t0 });
        assert_eq!((held, again), (Steady::HeldFrame { until: t0 + STEADY }, true), "the run asks for the next frame");
        let (held, _) = held.step(SteadyEvent::drew(false, false, false, true, t0 + MS(16)));
        assert_eq!(held, Steady::Hold { until: t0 + STEADY });
        let (held, _) = held.step(SteadyEvent::drew(true, true, false, true, t0 + MS(500)));
        assert_eq!(held, Steady::Hold { until: t0 + STEADY }, "a step half way through leaves the run's end where the hover put it");
        let (rest, again) = held.step(SteadyEvent::Rests { now: t0 + STEADY + MS(100) });
        assert_eq!((rest, again), (Steady::Rest, false), "and it ends a second after the hover");
    }

    /// A fade's frames start and renew the run, the first too when a timer asked for it (a poll whose update fades
    /// a row in): while something animates no frame is a timer's lone frame.
    #[test]
    fn a_fade_starts_the_run_even_when_a_timer_asked_for_its_first_frame() {
        let t0 = Instant::now();
        let (held, _) = Steady::Rest.step(SteadyEvent::drew(true, true, true, true, t0));
        assert_eq!(held, Steady::Hold { until: t0 + STEADY }, "the fade's first frame starts the run");
        let (held, _) = held.step(SteadyEvent::drew(true, false, true, true, t0 + MS(150)));
        assert_eq!(held, Steady::Hold { until: t0 + MS(150) + STEADY }, "each frame of the fade renews it");
    }

    /// A window that isn't focused holds no run, whatever asked for its frame.
    #[test]
    fn a_window_without_focus_holds_no_run() {
        let t0 = Instant::now();
        assert_eq!(Steady::Rest.step(SteadyEvent::drew(true, false, true, false, t0)), (Steady::Rest, false));
    }
}
