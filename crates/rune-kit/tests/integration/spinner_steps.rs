//! A Spinner steps 10 times a second: a frame drawn between two of its steps (here for a counter's change) leaves
//! its next wake at the next step's start, not a step from that frame.
use rune::{Cx, El, Env, Runtime, col, text};
use rune_kit::{Kit, Spinner};

struct State {
    n: u32,
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = Kit::neutral(true);
    col().size(200.0, 100.0).child(Spinner::new().build(&k)).child(text(s.n.to_string()))
}

#[test]
fn a_frame_between_two_steps_keeps_the_next_step_where_it_is() {
    let mut rt = Runtime::new(State { n: 0 }, view, (200.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let first = rt.wake_deadline().expect("a spinner wakes");
    assert!((first - 0.1).abs() < 1e-6, "the first step's wake: {first}");
    rt.update(|s, _| s.n += 1);
    rt.frame(0.05);
    let next = rt.wake_deadline().expect("a spinner wakes");
    assert!((next - 0.1).abs() < 1e-6, "still the step at 0.1, not 0.15: {next}");
}
