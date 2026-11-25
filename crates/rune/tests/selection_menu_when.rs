//! `El::selection_menu_item_when`: an app's item in the selection's menu offered only for some
//! selections, as a Comment on one passage is left out of a selection that spans two.
use rune::{Cx, El, Env, PopupMenu, Runtime, TextSelection, TextStyle, Tx, col, text};

#[derive(Default)]
struct S { picked: Vec<String>, other: u32 }

// Two passages in one selection group, as two posts of a page. The page's Comment is offered for
// a selection inside one passage and left out for one that spans both, which still copies whole;
// its Look up, offered for any, stays. The page's Comment, left out, keeps its id's place, so the
// group's own Comment does not come back in its stead.
fn passages(_: &S, _: &mut Cx<S>) -> El {
    let style = TextStyle::new(16.0, 400.0);
    let one = |sel: &TextSelection| sel.texts().iter().filter(|t| t.is_selected()).count() == 1;
    col().size(300.0, 100.0).selection_group(true)
        .selection_menu_item("comment", "Comment", |s: &mut S, _: &TextSelection, _: &mut Tx| s.other += 10)
        .child(col().key("page")
            .selection_menu_item_when("comment", "Comment", one, |s: &mut S, sel: &TextSelection, _: &mut Tx| s.picked.push(sel.text().to_owned()))
            .selection_menu_item("look", "Look up", |s: &mut S, _: &TextSelection, _: &mut Tx| s.other += 1)
            .child(text("first passage").key("p1").font(style).selectable(true))
            .child(text("second passage").key("p2").font(style).selectable(true)))
}

fn runtime() -> Runtime<S> {
    let mut rt = Runtime::new(S::default(), passages, (300.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn menu_at(rt: &mut Runtime<S>, x: f32, y: f32) -> PopupMenu {
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
    rt.popup_menu().expect("the selection menu").clone()
}

#[test]
fn an_item_offered_for_one_passage_is_left_out_for_a_selection_across_two_which_copies_whole() {
    let mut rt = runtime();
    let (_, y) = rt.find("p1").unwrap();
    for _ in 0..3 {
        rt.pointer_down(3.0, y);
        rt.pointer_up(3.0, y);
    }
    rt.frame(0.0);
    let menu = menu_at(&mut rt, 3.0, y);
    assert!(menu.find("copy").is_some() && menu.find("app:comment").is_some() && menu.find("app:look").is_some(), "{menu:?}");
    rt.resolve_popup(Some("app:comment")).unwrap();
    rt.frame(0.0);
    assert_eq!((rt.state.picked.clone(), rt.state.other), (vec!["first passage".to_owned()], 0), "the page's Comment, on one passage");

    let mut rt = runtime();
    let ((_, y1), (_, y2)) = (rt.find("p1").unwrap(), rt.find("p2").unwrap());
    rt.pointer_down(0.0, y1);
    rt.pointer_move(150.0, y2);
    rt.pointer_move(290.0, y2);
    rt.pointer_up(290.0, y2);
    rt.frame(0.0);
    assert_eq!(rt.selected_text().as_deref(), Some("first passage\nsecond passage"), "the selection spans both");
    let menu = menu_at(&mut rt, 3.0, y2);
    assert!(menu.find("copy").is_some() && menu.find("app:look").is_some(), "{menu:?}");
    assert_eq!(format!("{menu:?}").matches("\"app:comment\"").count(), 0, "no Comment, the page's or the group's: {menu:?}");
}
