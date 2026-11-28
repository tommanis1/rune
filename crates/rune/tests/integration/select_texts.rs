//! `El::select_texts`: a page, as a web page is. Every text inside it selects without saying so,
//! as one selection across all of them, the groups inside it taken in, so a drag crosses from a
//! heading into a message, a table's cells and the rows of a virtual list. A control's words
//! (`select_texts(false)`, as kit's controls say) are left alone; a row keeps its press; a page's
//! text shows the I-beam where nothing around it sets a cursor, and a row's pointer in a row; a
//! band that moves the window (`window_drag`) keeps its words for the move.

use rune::{Color, Cursor, Cx, El, Env, GrowthSpec, Runtime, ScrollSpec, TextStyle, TitlebarAction, col, row, text};
use crate::support::{self, click, command, drag, find, glyphs, glyphs_at, wait};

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
        // the hand moves on to the start of what it pressed, as a window is moved: Linux starts the move only once the
        // held pointer has gone past GTK's drag threshold
        let start = find(rt, key).rect[0];
        let action = rt.take_titlebar_action().or_else(|| { rt.pointer_move(start, y); rt.take_titlebar_action() });
        rt.pointer_up(start, y);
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

fn window_colour() -> Color { rune::color::hex("#3080ff").unwrap().alpha(0.3) }
fn own_colour() -> Color { rune::color::hex("#ff8000").unwrap().alpha(0.4) }

fn coloured_view(_: &S, cx: &mut Cx<S>) -> El {
    cx.selection_color(window_colour());
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
    col().w_full().h_full().padding(10.0).gap(12.0).select_texts(true)
        .child(text("a page's words").key("page").font(style).w_full())
        .child(text("a text that says selectable").key("said").font(style).w_full().selectable(true))
        .child(text("a text with its own colour").key("own").font(style).w_full().selectable(true).selection_color(own_colour()))
}

/// `Cx::selection_color`: one selection across a page draws in the window's colour, a page's
/// text and one saying selectable alike, but a text that sets its own keeps it.
#[test]
fn a_selection_draws_in_the_windows_colour_unless_a_text_sets_its_own() {
    let mut rt = Runtime::new(S::default(), coloured_view, (400.0, 300.0), Env::new(true, 2.0));
    rt.frame(0.0);
    let (a, c) = (glyphs(&rt, "page"), glyphs(&rt, "own"));
    drag(&mut rt, before(a[0]), (c[c.len() - 1].0 + 3.0, c[0].1));
    assert_eq!(rt.selected_text().as_deref(), Some("a page's words\na text that says selectable\na text with its own colour"));
    let (window, own) = (support::filled(&rt, window_colour()), support::filled(&rt, own_colour()));
    let at = |key: &str| { let e = find(&rt, key); e.rect[1] + e.rect[3] / 2.0 };
    let on = |boxes: &[[f32; 4]], y: f32| boxes.iter().any(|b| b[1] / 2.0 <= y && y <= (b[1] + b[3]) / 2.0);
    assert!(on(&window, at("page")) && on(&window, at("said")), "the window's colour under the first two: {window:?}");
    assert!(on(&own, at("own")) && !on(&window, at("own")), "its own under the third: {own:?}, {window:?}");
    assert!(support::filled(&rt, Color::WHITE.alpha(0.2)).is_empty(), "no default highlight left");
}

/// A page as wide as the window: a list beside a reply, one text of the list standing beside
/// the reply's paragraph, the gap under it and its list item, as a window's list of threads
/// stands beside the thread it shows; the item's marker a control's words, as kit's Markdown
/// draws it.
fn columns_view(_: &S, _: &mut Cx<S>) -> El {
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
    let t = |content: &str, key: &str| text(content.to_owned()).key(key).font(style);
    row().key("page").w_full().h_full().padding(10.0).gap(20.0).select_texts(true)
        .child(col().key("list").w(120.0).child(t("one two three four five six seven eight nine", "side").w_full().wrap()))
        .child(col().key("reply").w(300.0).gap(12.0)
            .child(t("a paragraph above it", "para").w_full())
            .child(row().key("item").w_full()
                .child(t("\u{2022}", "marker").w(20.0).select_texts(false))
                .child(t("the item's words here", "words").w(0.0).grow(1.0))))
}

/// A drag stays in the column it is in, though a text of the column beside shares its height
/// and so makes one band of the paragraph and the item below it (yaaihh N-1104 p1196: a
/// comment on a list item took the paragraph above it). Across the columns a drag still
/// selects as a page does.
#[test]
fn a_drag_in_a_column_stays_in_it_beside_a_column_that_shares_its_height() {
    let mut rt = Runtime::new(S::default(), columns_view, (500.0, 300.0), Env::new(true, 2.0));
    rt.frame(0.0);
    let (side, para, words) = (find(&rt, "side"), find(&rt, "para"), find(&rt, "words"));
    assert!(side.rect[1] < para.rect[1] + para.rect[3] && side.rect[1] + side.rect[3] > words.rect[1], "the list's text beside the gap: {:?} {:?} {:?}", side.rect, para.rect, words.rect);
    let w = glyphs(&rt, "words");
    // across some of its words ("the item's words here": t h e i t e m ' s w o r d s ...)
    drag(&mut rt, before(w[9]), before(w[13]));
    assert_eq!(rt.selected_text().as_deref(), Some("word"), "a drag across its words");
    wait(&mut rt);
    // back from its end past its marker
    let marker = support::centre(&find(&rt, "marker"));
    drag(&mut rt, (w[w.len() - 1].0 + 4.0, w[0].1), (marker.0, w[0].1));
    assert_eq!(rt.selected_text().as_deref(), Some("the item's words here"), "a drag back past its marker");
    wait(&mut rt);
    // a triple click whose pointer moves a point on the third press
    let at = w[4];
    for k in 0..3 {
        rt.pointer_move(at.0, at.1);
        rt.pointer_down(at.0, at.1);
        if k == 2 { rt.pointer_move(at.0 + 1.0, at.1 + 1.0); }
        rt.pointer_up(at.0, at.1);
    }
    support::tick(&mut rt);
    assert_eq!(rt.selected_text().as_deref(), Some("the item's words here"), "a triple click on its words");
    wait(&mut rt);
    // from the list into the item: across the columns, as a page selects
    let s = glyphs(&rt, "side");
    drag(&mut rt, before(s[0]), before(w[9]));
    let got = rt.selected_text().unwrap_or_default();
    assert!(got.starts_with("one two") && got.contains("a paragraph above it") && got.ends_with("the item's "), "{got:?}");
}
