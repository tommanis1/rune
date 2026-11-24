//! Layout reads of text highlights and keyed elements stay right while a list scrolls (frames
//! that reuse what a lookup found before) and after a commit moves what a key names.
use std::cell::RefCell;
use std::time::Instant;

use rune::{Color, Cx, El, Env, Runtime, ScrollSpec, TextHighlight, TextStyle, col, text};

struct S {
    hit_row: usize,
    /// Element keys read besides the highlight, so lookups go through an index.
    extra_reads: usize,
    seen: RefCell<Option<[f32; 4]>>,
    seen_rows: RefCell<Vec<Option<[f32; 4]>>>,
}

fn view(s: &S, cx: &mut Cx<S>) -> El {
    *s.seen.borrow_mut() = cx.window_layout(&format!("row{}/mark", s.hit_row));
    *s.seen_rows.borrow_mut() = (0..s.extra_reads).map(|i| cx.window_layout(&format!("row{i}"))).collect();
    let rows = (0..30).fold(col().w_full(), |c, i| {
        // Every row's text has a highlight keyed `mark`: the scoped read picks one row's.
        let body = text(format!("row {i} text with a mark in it"))
            .font(TextStyle::new(14.0, 400.0).lh(20.0))
            .text_highlight(TextHighlight::new(18..22, Color::WHITE).key("mark"));
        c.child(col().key(format!("row{i}")).w_full().h(40.0).py(10.0).child(body))
    });
    col().w_full().h_full().child(col().key("list").w_full().h(200.0).scroll(ScrollSpec { stick_bottom: false }).child(rows))
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..600 { if !rt.frame(1.0 / 60.0) { return; } }
    panic!("never settled");
}

/// The highlight `mark` in row `row` as `[x, y, w, h]`, and row `i`s rect, from the tree.
fn mark_of(rt: &Runtime<S>, row: usize) -> [f32; 4] {
    let scope = format!("/row{row}/");
    let e = rt.elements().into_iter()
        .find(|e| e.key.as_deref() == Some("mark") && e.path.contains(&scope))
        .unwrap_or_else(|| panic!("mark in row {row}"));
    e.rect
}

fn row_of(rt: &Runtime<S>, i: usize) -> [f32; 4] {
    let key = format!("row{i}");
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key.as_str())).expect("row").rect
}

fn close(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.75)
}

fn check(rt: &Runtime<S>, when: &str) {
    let seen = rt.state.seen.borrow().unwrap_or_else(|| panic!("{when}: read saw nothing"));
    let mark = mark_of(rt, rt.state.hit_row);
    assert!(close(seen, mark), "{when}: read {seen:?}, mark at {mark:?}");
    for (i, seen) in rt.state.seen_rows.borrow().iter().enumerate() {
        let seen = seen.unwrap_or_else(|| panic!("{when}: row{i} read saw nothing"));
        let row = row_of(rt, i);
        assert!(close(seen, row), "{when}: row{i} read {seen:?}, row at {row:?}");
    }
}

fn reads_follow_scrolls_and_commits(extra_reads: usize) {
    let s = S { hit_row: 6, extra_reads, seen: RefCell::new(None), seen_rows: RefCell::new(Vec::new()) };
    let mut rt = Runtime::new(s, view, (300.0, 300.0), Env::new(true, 1.0));
    rt.frame(0.0);
    settle(&mut rt);
    check(&rt, "first layout");

    for dy in [-120.0, -160.0, 200.0] {
        let before = mark_of(&rt, rt.state.hit_row)[1];
        rt.wheel(100.0, 100.0, dy);
        settle(&mut rt);
        assert_ne!(mark_of(&rt, rt.state.hit_row)[1], before, "the wheel scrolled");
        check(&rt, &format!("wheeled {dy}"));
    }

    // A commit names another row's highlight; frames after it look it up in the new tree.
    rt.update(|s, _| s.hit_row = 2);
    settle(&mut rt);
    check(&rt, "after the commit");
    rt.wheel(100.0, 100.0, 400.0);
    settle(&mut rt);
    check(&rt, "wheeled back after the commit");
}

#[test]
fn a_scoped_highlight_read_follows_scrolls_and_commits() {
    reads_follow_scrolls_and_commits(0);
}

#[test]
fn many_reads_follow_scrolls_and_commits() {
    reads_follow_scrolls_and_commits(12);
}


/// One text with many highlights, each keyed and read (yaaihh's message box: a hover region placed by a read of each
/// marked word's highlight): each read is its own highlight's rect, as the tree has it, when one read lays out only
/// the highlight it names; and a commit that adds highlights moves none of the others' reads.
struct Many {
    text: String,
    marks: usize,
    seen: RefCell<Vec<Option<[f32; 4]>>>,
}

const WORDS: &str = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen \
seventeen eighteen nineteen twenty one two three four five six seven eight nine ten eleven twelve thirteen fourteen \
fifteen sixteen seventeen eighteen nineteen twenty";

/// The byte ranges of TEXT's first N words.
fn words(text: &str, n: usize) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    for w in text.split(' ') {
        if out.len() == n { break; }
        out.push(at..at + w.len());
        at += w.len() + 1;
    }
    out
}

fn many_view(s: &Many, cx: &mut Cx<Many>) -> El {
    *s.seen.borrow_mut() = (0..s.marks).map(|i| cx.window_layout(&format!("w{i}"))).collect();
    let body = words(&s.text, s.marks).into_iter().enumerate().fold(
        text(s.text.clone()).font(TextStyle::new(14.0, 400.0).lh(20.0)).wrap(),
        |t, (i, r)| t.text_highlight(TextHighlight::new(r, Color::TRANSPARENT).key(format!("w{i}"))),
    );
    col().w(260.0).padding(8.0).child(body)
}

fn many_check(rt: &Runtime<Many>, when: &str) {
    let seen = rt.state.seen.borrow();
    assert_eq!(seen.len(), rt.state.marks, "{when}: a read for each highlight");
    for (i, seen) in seen.iter().enumerate() {
        let key = format!("w{i}");
        let mark = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key.as_str())).unwrap_or_else(|| panic!("{when}: highlight {key}")).rect;
        let seen = seen.unwrap_or_else(|| panic!("{when}: {key}'s read saw nothing"));
        assert!(close(seen, mark), "{when}: {key} read {seen:?}, highlight at {mark:?}");
    }
}

#[test]
fn each_of_a_texts_many_highlights_reads_its_own_rect() {
    let mut rt = Runtime::new(Many { text: WORDS.to_string(), marks: 12, seen: RefCell::new(Vec::new()) }, many_view, (300.0, 400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    for _ in 0..600 { if !rt.frame(1.0 / 60.0) { break; } }
    many_check(&rt, "12 highlights");
    rt.update(|s, _| s.marks = 40);
    for _ in 0..600 { if !rt.frame(1.0 / 60.0) { break; } }
    many_check(&rt, "40 highlights");
}

/// What reading a text's highlights costs grows with how many are read, not with their square: a frame with each of
/// 120 highlights of a text read takes at most 30 times one with 12 of them read (the least of five frames each; ten
/// times the reads: 8.3 times on the tower). A read that laid out every highlight of its text made the frame cost the
/// highlights squared, 93 times there (yaaihh's message box: 65 marked words, each read for its hover region, 130 ms
/// a frame).
#[test]
fn reading_a_texts_many_highlights_costs_each_once() {
    let long = [WORDS; 3].join(" ");
    let mut rt = Runtime::new(Many { text: long, marks: 12, seen: RefCell::new(Vec::new()) }, many_view, (300.0, 1200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let least = |rt: &mut Runtime<Many>, marks: usize| -> f64 {
        rt.update(|s, _| s.marks = marks);
        for _ in 0..600 { if !rt.frame(1.0 / 60.0) { break; } }
        many_check(rt, &format!("{marks} highlights"));
        (0..5).map(|_| { let t = Instant::now(); rt.invalidate(); rt.frame(1.0 / 60.0); t.elapsed().as_secs_f64() * 1e3 }).fold(f64::MAX, f64::min)
    };
    let few = least(&mut rt, 12);
    let many = least(&mut rt, 120);
    println!("a frame with 12 highlights read {few:.2} ms, with 120 {many:.2} ms ({:.1} times)", many / few);
    assert!(many <= 30.0 * few, "120 highlights read: {many:.2} ms a frame, {:.1} times the {few:.2} ms of 12", many / few);
}
