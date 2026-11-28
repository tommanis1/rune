//! An app's own items in the selection's menu: `El::selection_menu_item`, of an id only the
//! nearest element's, and `El::selection_menu_item_when`, offered only for some selections.
use rune::{Cx, El, Env, PopupMenu, Runtime, TextSelection, TextStyle, Tx, col, text};

#[derive(Default)]
struct State { picked: Vec<String>, inner: u32, other: u32 }

// A page's Comment around two texts; the first text's own element takes the Comment over.
fn view(_: &State, _: &mut Cx<State>) -> El {
    let style = TextStyle::new(16.0, 400.0);
    col().size(300.0, 100.0)
        .selection_menu_item("comment", "Comment", |s: &mut State, sel: &TextSelection, _: &mut Tx| s.picked.push(sel.text().to_owned()))
        .child(col().key("inner").selection_menu_item("comment", "Comment", |s: &mut State, _: &TextSelection, _: &mut Tx| s.inner += 1)
            .child(text("cccc").key("u").font(style).selectable(true)))
        .child(text("aaaa bbbb").key("t").font(style).selectable(true))
}

// Two passages in one selection group, as two posts of a page. The page's Comment is offered for
// a selection inside one passage and left out for one that spans both, which still copies whole;
// its Look up, offered for any, stays. The page's Comment, left out, keeps its id's place, so the
// group's own Comment does not come back in its stead.
fn passages(_: &State, _: &mut Cx<State>) -> El {
    let style = TextStyle::new(16.0, 400.0);
    let one = |sel: &TextSelection| sel.texts().iter().filter(|t| t.is_selected()).count() == 1;
    col().size(300.0, 100.0).selection_group(true)
        .selection_menu_item("comment", "Comment", |s: &mut State, _: &TextSelection, _: &mut Tx| s.other += 10)
        .child(col().key("page")
            .selection_menu_item_when("comment", "Comment", one, |s: &mut State, sel: &TextSelection, _: &mut Tx| s.picked.push(sel.text().to_owned()))
            .selection_menu_item("look", "Look up", |s: &mut State, _: &TextSelection, _: &mut Tx| s.other += 1)
            .child(text("first passage").key("p1").font(style).selectable(true))
            .child(text("second passage").key("p2").font(style).selectable(true)))
}

fn runtime(view: fn(&State, &mut Cx<State>) -> El) -> Runtime<State> {
    let mut rt = Runtime::new(State::default(), view, (300.0, 100.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn menu_at(rt: &mut Runtime<State>, x: f32, y: f32) -> PopupMenu {
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
    rt.popup_menu().expect("the selection menu").clone()
}

fn select_line(rt: &mut Runtime<State>, y: f32) {
    for _ in 0..3 {
        rt.pointer_down(3.0, y);
        rt.pointer_up(3.0, y);
    }
    rt.frame(0.0);
}

#[test]
fn the_selection_menu_offers_the_apps_items_of_an_id_the_nearests() {
    let mut rt = runtime(view);
    let (_, y) = rt.find("t").unwrap();
    select_line(&mut rt, y);
    let menu = menu_at(&mut rt, 3.0, y);
    assert!(menu.find("copy").is_some() && menu.find("app:comment").is_some(), "{menu:?}");
    rt.resolve_popup(Some("app:comment")).unwrap();
    rt.frame(0.0);
    assert_eq!(rt.state.picked, ["aaaa bbbb"], "the page's Comment, with the selection");

    // inside the inner element, its own Comment takes the page's place
    let (_, y) = rt.find("u").unwrap();
    let menu = menu_at(&mut rt, 3.0, y);
    assert_eq!(format!("{menu:?}").matches("\"app:comment\"").count(), 1, "{menu:?}");
    rt.resolve_popup(Some("app:comment")).unwrap();
    rt.frame(0.0);
    assert_eq!((rt.state.inner, rt.state.picked.len()), (1, 1));
}

#[test]
fn an_item_offered_for_one_passage_is_left_out_for_a_selection_across_two_which_copies_whole() {
    let mut rt = runtime(passages);
    let (_, y) = rt.find("p1").unwrap();
    select_line(&mut rt, y);
    let menu = menu_at(&mut rt, 3.0, y);
    assert!(menu.find("copy").is_some() && menu.find("app:comment").is_some() && menu.find("app:look").is_some(), "{menu:?}");
    rt.resolve_popup(Some("app:comment")).unwrap();
    rt.frame(0.0);
    assert_eq!((rt.state.picked.clone(), rt.state.other), (vec!["first passage".to_owned()], 0), "the page's Comment, on one passage");

    let mut rt = runtime(passages);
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
