//! `El::on_highlight_press`: a click on a keyed highlight of selectable text is heard by the
//! nearest element around it that listens; a drag over it, which selects, is not.
use rune::{Cx, El, Env, Runtime, TextHighlight, TextStyle, Tx, col, oklch, text};

#[derive(Default)]
struct State { marks: Vec<String> }

fn view(_: &State, _: &mut Cx<State>) -> El {
    col().size(300.0, 100.0)
        .on_highlight_press(|s: &mut State, key: &str, _: &mut Tx| s.marks.push(key.to_owned()))
        .child(text("aaaa bbbb").key("t").font(TextStyle::new(16.0, 400.0)).selectable(true)
            .text_highlight(TextHighlight::new(5..9, oklch(0.9, 0.1, 90.0)).key("hl")))
}

#[test]
fn a_click_on_a_keyed_highlight_is_heard_and_a_drag_over_it_is_not() {
    let mut rt = Runtime::new(State::default(), view, (300.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("hl").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    assert_eq!(rt.state.marks, ["hl"]);
    rt.pointer_down(3.0, y);
    rt.pointer_up(3.0, y);
    rt.frame(0.0);
    assert_eq!(rt.state.marks, ["hl"], "outside the highlight");
    rt.pointer_down(x, y);
    rt.pointer_move(3.0, y);
    rt.pointer_up(3.0, y);
    rt.frame(0.0);
    assert_eq!(rt.state.marks, ["hl"], "a drag that selected text");
}
