//! A link drawn as a pill takes the pointer on its whole chip (runtime/selection/links.rs `link_boxes`).
//!
//! An integration test, so it builds rune as a library: rune's own lib tests need one rustc of about 18 GB, over the
//! build machine's 10 GB a job (as tests/field_ghost.rs).
use rune::{Cx, El, Env, Link, PillStyle, Runtime, col, rich};

/// A link drawn as a pill is pressed on its chip's rim, the room before its label, as on its label; a press off the
/// chip is the element's under the text (the owner's one-click choices, N-1104 p501: a press on a choice's rim went
/// to the box under it).
#[test]
fn a_press_on_a_link_chips_rim_presses_the_link() {
    #[derive(Default)]
    struct State { links: Vec<String>, presses: u32 }
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col().key("box").size(300.0, 40.0).on_press(|s: &mut State| s.presses += 1)
            .child(rich("yes or no", Vec::new()).key("para")
                .pill(0..3, PillStyle::new())
                .link(Link::new(0..3, "yes"))
                .on_link(|s: &mut State, id, _| s.links.push(id.into())))
    }
    let mut rt = Runtime::new(State::default(), view, (300.0, 40.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let press = |rt: &mut Runtime<State>, x: f32, y: f32| {
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
    };
    let label = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("yes")).expect("the link is an element").rect;
    let y = (label[1] + label[3] * 0.5).round();
    // inside the chip, before its label's first glyph (the lead is the chip's margin and padding, at least 4.5)
    press(&mut rt, 3.0, y);
    assert_eq!((rt.state.links.clone(), rt.state.presses), (vec!["yes".to_string()], 0), "the chip's rim is the link's");
    press(&mut rt, 290.0, y);
    assert_eq!((rt.state.links.len(), rt.state.presses), (1, 1), "off the chip, the box under the text");
}
