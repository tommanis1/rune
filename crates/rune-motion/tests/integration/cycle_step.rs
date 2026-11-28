//! A stepped cycle (`Cycle::fps` above 0) holds one value for each of its steps; a display-rate one moves on.
use rune_motion::Cycle;

static RAMP: [(f32, f32); 2] = [(0.0, 0.0), (1.0, 1.0)];

fn ramp(fps: f32) -> Cycle {
    Cycle { period: 1.0, phase: 0.0, stops: &RAMP, still: 0.0, fps }
}

#[test]
fn a_stepped_cycle_holds_one_value_for_each_step() {
    let c = ramp(10.0);
    assert_eq!(c.sample(0.31), c.sample(0.3), "inside one step, the step's start");
    assert_eq!(c.sample(0.399), c.sample(0.3));
    assert!(c.sample(0.4) > c.sample(0.399), "the next step");
    assert!((c.sample(0.35) - 0.3).abs() < 1e-4, "the value at the step's start");
}

#[test]
fn a_display_rate_cycle_moves_on_between_frames() {
    let c = ramp(Cycle::DISPLAY_RATE);
    assert!(c.sample(0.31) > c.sample(0.3));
}
