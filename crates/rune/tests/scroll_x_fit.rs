//! `El::w_fit` as a horizontal scroll viewport's content: it fills the viewport and wraps its words to it, and only
//! what cannot wrap below the viewport's width makes it wider, so it scrolls. Content with no width, or `w_full`, is
//! laid out unwrapped (`scroll_x`'s doc), so it scrolls whenever its words are longer than the viewport.
use rune::{Cx, El, Env, Runtime, col, el, text};

struct S {
    /// What the content cannot be narrower than: a block this wide in it.
    least: f32,
    /// The content's width: `w_fit` or, as before, none.
    fit: bool,
    /// Its words.
    words: &'static str,
}

const WORDS: &str = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen";

fn view(s: &S, _: &mut Cx<S>) -> El {
    let content = col().key("content").child(text(s.words).wrap().key("words")).child(el().key("block").w(s.least).h(10.0));
    let content = if s.fit { content.w_fit() } else { content };
    col().w_full().h_full().child(col().key("view").w_full().scroll_x().child(content))
}

fn app(s: S) -> Runtime<S> {
    let mut rt = Runtime::new(s, view, (300.0, 300.0), Env::new(false, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<S>) {
    for _ in 0..120 {
        if !rt.frame(1.0 / 60.0) {
            return;
        }
    }
}

fn rect(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}")).rect
}

#[test]
fn fit_content_fills_the_viewport_and_wraps_to_it() {
    let rt = app(S { least: 40.0, fit: true, words: WORDS });
    let (c, w) = (rect(&rt, "content"), rect(&rt, "words"));
    assert!((c[2] - 300.0).abs() < 0.5, "as wide as the viewport: {c:?}");
    assert!(w[2] <= 300.5, "the words wrapped to it: {w:?}");
    // two words: still the viewport's width, not theirs (`min-width: 100%`)
    let rt = app(S { least: 40.0, fit: true, words: "one two" });
    assert!((rect(&rt, "content")[2] - 300.0).abs() < 0.5, "fills the viewport: {:?}", rect(&rt, "content"));
    // unwrapped, as without a width: the same words on one line, wider than the viewport
    let rt = app(S { least: 40.0, fit: false, words: WORDS });
    assert!(rect(&rt, "content")[2] > 300.5, "no width: unwrapped {:?}", rect(&rt, "content"));
}

#[test]
fn fit_content_wider_only_by_what_cannot_wrap_and_then_it_scrolls() {
    let mut rt = app(S { least: 500.0, fit: true, words: WORDS });
    let c = rect(&rt, "content");
    assert!((c[2] - 500.0).abs() < 0.5, "as wide as what cannot wrap: {c:?}");
    rt.wheel_xy(150.0, 20.0, -400.0, 0.0);
    settle(&mut rt);
    let moved = rect(&rt, "content");
    assert!((moved[0] - (c[0] - 200.0)).abs() < 1.0, "scrolled to its end, 200 along: {c:?} then {moved:?}");
}
