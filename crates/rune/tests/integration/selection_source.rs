//! `El::source_map`: a selection's place in the document its text was rendered from
//! (`SelectedText::source`), markup left out.
use std::ops::Range;

use rune::{Cx, El, Env, Runtime, TextSelection, TextStyle, Tx, col, text};

#[derive(Default)]
struct State { picked: Vec<(String, Vec<Range<usize>>)>, heard: Vec<Vec<Range<usize>>> }

fn sources(sel: &TextSelection) -> Vec<Range<usize>> { sel.texts().iter().flat_map(|t| t.source().iter().cloned()).collect() }

// "aaaa bbbb&" rendered from "**aaaa** bbbb ... &amp; ": the bold markers draw nothing, the
// entity draws one byte.
fn view(_: &State, _: &mut Cx<State>) -> El {
    col().size(300.0, 100.0)
        .selection_menu_item("comment", "Comment", |s: &mut State, sel: &TextSelection, _: &mut Tx| s.picked.push((sel.text().to_owned(), sources(sel))))
        .on_selection_change(|s: &mut State, change, _| if let Some(sel) = change.selection() { s.heard.push(sources(sel)); })
        .child(text("aaaa bbbb&").key("t").font(TextStyle::new(16.0, 400.0)).selectable(true)
            .source_map(vec![(2..6, 0..4), (8..13, 4..9), (20..26, 9..10)]))
}

#[test]
fn the_selections_source_leaves_the_markup_out() {
    let mut rt = Runtime::new(State::default(), view, (300.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (_, y) = rt.find("t").unwrap();
    for _ in 0..3 {
        rt.pointer_down(3.0, y);
        rt.pointer_up(3.0, y);
    }
    rt.frame(0.0);
    rt.secondary_down(3.0, y);
    rt.secondary_up(3.0, y);
    rt.frame(0.0);
    rt.resolve_popup(Some("app:comment")).unwrap();
    rt.frame(0.0);
    assert_eq!(rt.state.picked, [("aaaa bbbb&".to_owned(), vec![2..6, 8..13, 20..26])], "the bold markers are left out");
}

#[test]
fn selected_bytes_map_to_source_bytes_an_entity_as_a_whole() {
    let mut rt = Runtime::new(State::default(), view, (300.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    for range in [1..3, 3..6, 9..10] {
        rt.update(move |_, tx| tx.select_text("t", range.clone()));
        rt.frame(0.0);
    }
    // a selection a handler asks for is made after its commit, and heard the frame after
    rt.frame(0.0);
    assert_eq!(rt.state.heard, [vec![3..5], vec![5..6, 8..10], vec![20..26]]);
}
