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

#[test]
fn a_closed_stroke_trims_and_dashes_along_one_ring() {
    let w = Color::WHITE;
    let butt = |pts: Vec<[f32; 2]>| Shape::new().stroke_with(pts, false, 1.0, rune::LineCap::Butt, w);
    let sq = Shape::new().stroke_with(vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]], true, 1.0, rune::LineCap::Butt, w);
    // 16 points round: the first half, then the second back to the start
    assert_eq!(sq.trimmed(0.0, 0.5), butt(vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]));
    assert_eq!(sq.trimmed(0.5, 1.0), butt(vec![[4.0, 4.0], [0.0, 4.0], [0.0, 0.0]]));
    // the same ring dashed: one dash of 16 is the whole way round, open
    assert_eq!(sq.dashed(16.0, 1.0), butt(vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0], [0.0, 0.0]]));
    // a closed stroke of two points has no way back: as long as its one segment either way
    let two = Shape::new().stroke_with(vec![[0.0, 0.0], [4.0, 0.0]], true, 1.0, rune::LineCap::Butt, w);
    assert_eq!(two.trimmed(0.0, 0.5), butt(vec![[0.0, 0.0], [2.0, 0.0]]));
    assert_eq!(two.dashed(2.0, 2.0), butt(vec![[0.0, 0.0], [2.0, 0.0]]));
}
