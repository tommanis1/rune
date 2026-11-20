//! `Dialog::fill`: a panel as tall as the window for long content, its header fixed while the
//! body scrolls.
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, ScrollSpec, col, el};
use rune_kit::{Dialog, Kit, root};

struct State { open: bool }
fn view(s: &State, _: &mut Cx<State>) -> El {
    let k = Kit::neutral(true);
    let mut layer = Vec::new();
    let rows: Vec<El> = (0..100).map(|i| el().key(format!("row{i}")).w_full().h(24.0)).collect();
    Dialog::new("log", "The whole log").width(600.0).fill().open(s.open)
        .on_close(|s: &mut State| s.open = false)
        .child(col().key("scroll").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).children(rows))
        .build(&k, &mut layer);
    root(el().w_full().h_full(), layer)
}
fn settle(rt: &mut Runtime<State>) { for _ in 0..60 { rt.frame(1.0 / 60.0); } }
fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect
}
fn bottom(r: [f32; 4]) -> f32 { r[1] + r[3] }

#[test]
fn a_fill_dialog_is_as_tall_as_the_window_and_scrolls_its_body_under_a_fixed_header() {
    let mut rt = Runtime::new(State { open: true }, view, (1000.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    let panel = rect(&rt, "log-dialog");
    assert_eq!((panel[1], panel[3]), (16.0, 800.0 - 32.0), "the window less the layer's margin");
    assert_eq!(panel[2], 600.0);
    let scroll = rect(&rt, "scroll");
    assert_eq!(bottom(scroll), bottom(panel), "the body's scroll view ends at the panel's foot");
    assert!(scroll[3] < 100.0 * 24.0, "the rows are taller than the view: {scroll:?}");
    let close = rect(&rt, "close");
    assert!(close[1] < scroll[1], "the Close is in the header above the body");
    // To the end of the body: the header and its Close stay where they were.
    for _ in 0..40 {
        rt.wheel(scroll[0] + 10.0, scroll[1] + 10.0, -100_000.0);
        rt.frame(1.0 / 120.0);
    }
    settle(&mut rt);
    assert_eq!(rect(&rt, "close"), close, "the Close doesn't move while the body scrolls");
    assert_eq!(rect(&rt, "log-dialog"), panel);
    let last = rect(&rt, "row99");
    assert!((bottom(last) - bottom(scroll)).abs() < 1.0, "the last row ends the view: {last:?} in {scroll:?}");
}

#[test]
fn escape_closes_a_fill_dialog() {
    let mut rt = Runtime::new(State { open: true }, view, (1000.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    rt.frame(0.0);
    assert!(!rt.state.open);
}

#[test]
fn a_fill_dialog_follows_the_window_height() {
    let mut rt = Runtime::new(State { open: true }, view, (1000.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt.set_viewport((1000.0, 500.0), 1.0);
    settle(&mut rt);
    let panel = rect(&rt, "log-dialog");
    assert_eq!((panel[1], panel[3]), (16.0, 500.0 - 32.0));
    assert_eq!(bottom(rect(&rt, "scroll")), bottom(panel));
}
