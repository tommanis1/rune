//! An arrowhead's corners: its tip where given, its base `len` back along its direction and
//! `width` across, so a line drawn to the tip runs under it. As an integration test: rune's lib
//! tests need one rustc over a build job's memory.

use rune::shape::arrowhead;

#[test]
fn an_arrowhead_has_its_tip_where_given_and_its_base_behind_it() {
    // pointing right: the base 4 back, 6 across
    assert_eq!(arrowhead([10.0, 0.0], [1.0, 0.0], 4.0, 6.0), vec![[10.0, 0.0], [6.0, 3.0], [6.0, -3.0]]);
    // pointing down, as a wire into the box under it
    assert_eq!(arrowhead([6.0, 20.0], [0.0, 1.0], 7.0, 8.0), vec![[6.0, 20.0], [2.0, 13.0], [10.0, 13.0]]);
    // a fill of three corners: painted as one triangle
    let s = rune::Shape::new().fill(arrowhead([6.0, 20.0], [0.0, 1.0], 7.0, 8.0), rune::Color::WHITE);
    assert!(!s.is_empty());
}
