//! A sidebar row that reorders and can also be dropped outside its list (`SidebarRow::reorder_or_out`), and a row that
//! does not reorder but hears each phase of its drag (`SidebarRow::on_drag`), through the runtime.

use rune::{Cx, Drag, El, Env, Phase, Runtime, Tx, col, el, row};
use rune_kit::Kit;
use rune_kit::shell::{Reorder, SidebarRow};

/// The list's width: the pointer right of it is outside the list.
const LIST: f32 = 240.0;

#[derive(Default)]
struct S {
    reorder: Reorder,
    /// The rows not reordered: they hear their drag (`on_drag`) and their selects instead.
    plain: bool,
    dropped: Vec<(usize, usize)>,
    /// The rows `out` took on Up.
    taken: Vec<usize>,
    /// Each phase `out`, or a plain row's drag, heard.
    heard: Vec<Phase>,
    selects: usize,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let k = Kit::neutral(true);
    let list = col().w(LIST).h(400.0).children((0..3).map(|i| {
        let r = SidebarRow::new(format!("Row {i}"));
        let r = if s.plain {
            r.on_drag(|s: &mut S, d: &Drag, _: &mut Tx| s.heard.push(d.phase)).on_select(|s: &mut S, _: &mut Tx| s.selects += 1)
        } else {
            r.reorder_or_out(&s.reorder, i, 3, |s: &mut S| &mut s.reorder, |s: &mut S, from, to| s.dropped.push((from, to)),
                move |s: &mut S, d: &Drag, _: &mut Tx| {
                    s.heard.push(d.phase);
                    let outside = d.window_point()[0] > LIST;
                    if outside && d.phase == Phase::Up {
                        s.taken.push(i);
                    }
                    outside
                })
        };
        r.build(&k).key(format!("r{i}"))
    }));
    row().size(LIST + 200.0, 400.0).child(list).child(el().w(200.0).h(400.0))
}

fn runtime(plain: bool) -> Runtime<S> {
    let mut rt = Runtime::new(S { plain, ..S::default() }, view, (LIST + 200.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

/// The middle of row `i`.
fn at(rt: &Runtime<S>, i: usize) -> (f32, f32) {
    let key = format!("r{i}");
    let r = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key.as_str())).expect("the row").rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

/// A drag from (X, Y) down by DY, then to (TO_X, Y + DY), released there.
fn drag(rt: &mut Runtime<S>, (x, y): (f32, f32), dy: f32, to_x: f32) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x, y + dy);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(to_x, y + dy);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(to_x, y + dy);
    rt.frame(1.0 / 60.0);
}

#[test]
fn a_reordering_row_dropped_outside_the_list_goes_to_out_and_back_to_its_place() {
    let mut rt = runtime(false);
    let pitch = at(&rt, 2).1 - at(&rt, 1).1;
    let from = at(&rt, 1);
    drag(&mut rt, from, pitch, LIST + 100.0);
    assert_eq!(rt.state.taken, [1], "out took the drop");
    assert!(rt.state.dropped.is_empty(), "the list keeps its order");
    assert_eq!(rt.state.reorder.dragging(), None);
    let heard = &rt.state.heard;
    assert!(heard.first() == Some(&Phase::Down) && heard.contains(&Phase::Move) && heard.last() == Some(&Phase::Up), "{heard:?}");
}

#[test]
fn a_reordering_row_dropped_inside_the_list_moves_as_before() {
    let mut rt = runtime(false);
    let pitch = at(&rt, 2).1 - at(&rt, 1).1;
    let (x, y) = at(&rt, 1);
    drag(&mut rt, (x, y), pitch, x);
    assert_eq!(rt.state.dropped, [(1, 2)]);
    assert!(rt.state.taken.is_empty(), "out returned false inside the list");
}

#[test]
fn a_row_that_does_not_reorder_hears_its_drag_and_a_still_press_selects_it() {
    let mut rt = runtime(true);
    let from = at(&rt, 0);
    drag(&mut rt, from, 40.0, LIST + 100.0);
    assert_eq!(rt.state.heard.first(), Some(&Phase::Down));
    assert!(rt.state.heard.contains(&Phase::Move) && rt.state.heard.last() == Some(&Phase::Up), "{:?}", rt.state.heard);
    let before = rt.state.selects;
    let (x, y) = at(&rt, 2);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.selects, before + 1, "a press that does not move is a select");
}
