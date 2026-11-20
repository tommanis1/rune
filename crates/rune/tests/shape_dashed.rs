//! A dashed shape: each stroke cut into dashes from its start, each with the stroke's own width,
//! caps and colour, round a corner and round a closed stroke to its start; fills stay whole (an
//! arrowhead on a dashed wire), the view box kept. As an integration test: rune's lib tests need
//! one rustc over a build job's memory.

use rune::{Color, Shape};

#[test]
fn a_dashed_shape_cuts_each_stroke_into_dashes_and_keeps_its_fills() {
    let w = Color::WHITE;
    let head = vec![[26.0, 0.0], [30.0, 3.0], [26.0, 6.0]];
    let s = Shape::new().stroke(vec![[0.0, 0.0], [30.0, 0.0]], 1.5, w).fill(head.clone(), w).view_box(30.0, 6.0);
    let dashes = Shape::new()
        .stroke(vec![[0.0, 0.0], [5.0, 0.0]], 1.5, w)
        .stroke(vec![[10.0, 0.0], [15.0, 0.0]], 1.5, w)
        .stroke(vec![[20.0, 0.0], [25.0, 0.0]], 1.5, w)
        .fill(head, w)
        .view_box(30.0, 6.0);
    assert_eq!(s.dashed(5.0, 5.0), dashes, "the head stays whole and the view box with it");
    // a dash across a corner goes round it; the last stops at the end
    let l = Shape::new().stroke(vec![[0.0, 0.0], [0.0, 4.0], [8.0, 4.0]], 1.0, w);
    assert_eq!(l.dashed(6.0, 3.0), Shape::new().stroke(vec![[0.0, 0.0], [0.0, 4.0], [2.0, 4.0]], 1.0, w).stroke(vec![[5.0, 4.0], [8.0, 4.0]], 1.0, w));
    // a closed stroke runs round to its start, in open dashes
    let sq = Shape::new().stroke_with(vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]], true, 1.0, rune::LineCap::Butt, w);
    let cut = Shape::new()
        .stroke_with(vec![[0.0, 0.0], [4.0, 0.0], [4.0, 2.0]], false, 1.0, rune::LineCap::Butt, w)
        .stroke_with(vec![[4.0, 4.0], [0.0, 4.0], [0.0, 2.0]], false, 1.0, rune::LineCap::Butt, w);
    assert_eq!(sq.dashed(6.0, 2.0), cut);
    // no dash or no gap: as it was
    assert_eq!(s.dashed(0.0, 5.0), s);
    assert_eq!(s.dashed(5.0, 0.0), s);
}
