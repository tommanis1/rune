//! `El::select_texts`: a page, as a web page is. Every text inside it selects without saying so,
//! as one selection across all of them, the groups inside it taken in, so a drag crosses from a
//! heading into a message, a table's cells and the rows of a virtual list. A control's words
//! (`select_texts(false)`, as kit's controls say) are left alone; a row keeps its press; a page's
//! text shows the I-beam where nothing around it sets a cursor, and a row's pointer in a row; a
//! band that moves the window (`window_drag`) keeps its words for the move.
mod support;

use rune::{Cursor, Cx, El, Env, GrowthSpec, Runtime, ScrollSpec, TextStyle, TitlebarAction, col, row, text};
use support::{click, command, drag, find, glyphs, glyphs_at, wait};

#[derive(Default)]
struct S { pressed: u32, plain: bool }

fn view(s: &S, _: &mut Cx<S>) -> El {
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
    let t = |content: &str, key: &str| text(content.to_owned()).key(key).font(style).w_full();
    col().key("page").w_full().h_full().padding(10.0).gap(12.0).select_texts(!s.plain)
        .child(t("a heading here", "head"))
        // a message in a group of its own, as a Markdown block draws one
        .child(col().key("msg").w(400.0).gap(6.0).selection_group(true)
            .child(t("first message line", "m1"))
            .child(t("second message line", "m2")))
        .child(row().key("cells").w(400.0).child(t("left", "c0").w(120.0)).child(t("right", "c1").w(120.0)))
        // a control: its words aren't the page's text
        .child(row().key("button").w(120.0).h(24.0).select_texts(false).cursor(Cursor::Pointer)
            .on_press(|s: &mut S| s.pressed += 1)
            .child(t("Press me", "label")))
        // a row that opens something: its press stays, its words select by a drag
        .child(row().key("row").w(400.0).h(24.0).cursor(Cursor::Pointer)
            .on_press(|s: &mut S| s.pressed += 10)
            .child(t("a row to open", "rowtext")))
        .child(t("the last line", "last"))
}

fn runtime(plain: bool) -> Runtime<S> {
    let mut rt = Runtime::new(S { plain, ..S::default() }, view, (500.0, 500.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt
}

/// Just left of glyph `g` (a space draws none: "a heading" is a, h, e, ...).
fn before(g: (f32, f32)) -> (f32, f32) { (g.0 - 3.0, g.1) }

#[test]
fn a_drag_crosses_a_pages_texts_and_the_groups_inside_it() {
    let mut rt = runtime(false);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let head = glyphs(&rt, "head");
    let last = glyphs(&rt, "last");
    // From "heading" down to "last", across the message's group, the cells, the control and the
    // row: the cells side by side joined by a tab, the control's words left out
    drag(&mut rt, before(head[1]), before(last[3]));
    let got = rt.selected_text().unwrap_or_default();
    assert_eq!(got, "heading here\nfirst message line\nsecond message line\nleft\tright\na row to open\nthe ");
    assert_eq!(find(&rt, "m2").selected.as_deref(), Some("second message line"), "the message's group taken in");
    assert_eq!(find(&rt, "label").selected, None);
    assert_eq!(rt.state.pressed, 0, "a drag that selects presses nothing");
    command(&mut rt, 'c');
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(got.as_str()), "copied as selected");
}

#[test]
fn without_a_page_its_texts_select_as_they_say() {
    let mut rt = runtime(true);
    let head = glyphs(&rt, "head");
    let last = glyphs(&rt, "last");
    drag(&mut rt, before(head[1]), before(last[3]));
    assert_eq!(rt.selected_text(), None, "no text says selectable");
}

#[test]
fn a_rows_text_and_a_controls_keep_their_presses() {
    let mut rt = runtime(false);
    let at = support::centre(&find(&rt, "rowtext"));
    click(&mut rt, at);
    assert_eq!(rt.state.pressed, 10, "a click on the row's words presses the row");
    wait(&mut rt);
    let at = support::centre(&find(&rt, "label"));
    click(&mut rt, at);
    assert_eq!(rt.state.pressed, 11, "a click on the control's words presses it");
}

#[test]
fn a_pages_text_shows_the_ibeam_and_a_rows_text_the_rows_pointer() {
    let mut rt = runtime(false);
    let at = |rt: &mut Runtime<S>, key: &str| {
        let (x, y) = support::centre(&find(rt, key));
        rt.pointer_move(x, y);
        support::tick(rt);
        rt.cursor()
    };
    assert_eq!(at(&mut rt, "head"), Cursor::Text);
    assert_eq!(at(&mut rt, "m1"), Cursor::Text);
    assert_eq!(at(&mut rt, "rowtext"), Cursor::Pointer, "the row's");
    assert_eq!(at(&mut rt, "label"), Cursor::Pointer, "the control's");
    let mut plain = runtime(true);
    assert_eq!(at(&mut plain, "head"), Cursor::Default, "no page, no I-beam");
}

#[test]
fn cmd_a_in_a_page_takes_all_its_texts() {
    let mut rt = runtime(false);
    let at = support::centre(&find(&rt, "m1"));
    click(&mut rt, at);
    command(&mut rt, 'a');
    let got = rt.selected_text().unwrap_or_default();
    assert!(got.starts_with("a heading here") && got.ends_with("the last line") && !got.contains("Press me"), "{got:?}");
}

fn rows_view(_: &S, _: &mut Cx<S>) -> El {
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
    col().w_full().h_full().select_texts(true).child(
        col().key("scroll").w_full().grow(1.0).scroll(ScrollSpec { stick_bottom: false }).child(
            col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(400, 60.0,
                |_: &S, i| format!("r{i}").into(),
                move |_: &S, i| col().w_full().h(60.0).padding(6.0).selection_group(true).children([
                    text(format!("row {i} title")).key("a").font(style).w_full(),
                    text(format!("row {i} body")).key("b").font(style).w_full(),
                ]))))
}

#[test]
fn a_virtual_lists_rows_in_a_page_select_across_rows() {
    let mut rt = Runtime::new(S::default(), rows_view, (400.0, 400.0), Env::new(true, 2.0));
    rt.frame(0.0);
    let a = glyphs_at(&rt, "#0/scroll/rows/r0/a");
    let b = glyphs_at(&rt, "#0/scroll/rows/r1/b");
    drag(&mut rt, (a[0].0 - 1.5, a[0].1), (b[b.len() - 1].0 + 3.0, b[0].1));
    assert_eq!(rt.selected_text().as_deref(), Some("row 0 title\nrow 0 body\nrow 1 title\nrow 1 body"), "each row's group taken in by the page");
}

fn band_view(_: &S, _: &mut Cx<S>) -> El {
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
    col().w_full().h_full().select_texts(true)
        .child(row().key("bar").w_full().h(40.0).center_y().window_drag()
            .child(text("the window's title").key("title").font(style)))
        .child(text("a page line").key("line").font(style).w_full())
}

#[test]
fn a_band_that_moves_the_window_keeps_its_words_for_the_move() {
    let mut rt = Runtime::new(S::default(), band_view, (400.0, 200.0), Env::new(true, 2.0));
    rt.frame(0.0);
    let press = |rt: &mut Runtime<S>, key: &str| {
        let (x, y) = support::centre(&find(rt, key));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        let action = rt.take_titlebar_action();
        rt.pointer_up(x, y);
        support::tick(rt);
        action
    };
    assert!(press(&mut rt, "title") == Some(TitlebarAction::Drag), "a press on the title moves the window");
    assert!(press(&mut rt, "line").is_none(), "a press on the page's line doesn't");
    let (title, line) = (glyphs(&rt, "title"), glyphs(&rt, "line"));
    drag(&mut rt, before(line[0]), (line[line.len() - 1].0 + 3.0, line[0].1));
    assert_eq!(rt.selected_text().as_deref(), Some("a page line"));
    assert!(!title.is_empty());
    assert_eq!(find(&rt, "title").selected, None, "the title isn't the page's text");
}
