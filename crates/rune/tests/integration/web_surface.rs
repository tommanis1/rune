//! `El::web_surface` and `rune::web_surface`: which pages a view may load; the rect each drawn view gets (device
//! pixels, cut to its clip, none once scrolled out or gone); views asked warm (`warm`) or closed (`close`) before a
//! frame makes them: each asked once by its id, the last ask's page kept, oldest first. What a frame does with the
//! views (views.rs: made hidden, moved to a new page, closed when not drawn, a close kept while drawn) runs on Windows
//! only and is not tested here.
use rune::web_surface::{close, loopback, warm, warm_waiting};
use rune::{Cx, El, Env, Runtime, ScrollSpec, WebSurface, col, el, text};

#[test]
fn only_pages_on_127_0_0_1_load() {
    for ok in ["http://127.0.0.1:3000/", "http://127.0.0.1:3000/?folder=/x&tkn=a", "https://127.0.0.1/", "http://127.0.0.1", "about:blank"] {
        assert!(loopback(ok), "{ok}");
    }
    for no in ["http://localhost:3000/", "http://127.0.0.1.evil.com/", "http://evil.com/?h=127.0.0.1", "file:///etc/passwd", "http://127.0.0.1:/", "http://127.0.0.1:80x/", "http://x@evil.com/", "javascript:alert(1)", "http://10.0.0.1:3000/"] {
        assert!(!loopback(no), "{no}");
    }
}

fn page(id: &str, w: f32, h: f32) -> El {
    el().size(w, h).web_surface(WebSurface::new(id, "http://127.0.0.1:4000/"))
}

/// The views the last frame drew: each id and its visible rect (x, y, width, height).
fn drawn<S>(rt: &Runtime<S>) -> Vec<(String, [f32; 4])> {
    rt.web_surfaces().into_iter().map(|(s, rect)| (s.id, rect)).collect()
}

#[test]
fn each_drawn_web_surface_gives_its_rect_and_one_gone_gives_none() {
    let mut rt = Runtime::new(true, |shown: &bool, _: &mut Cx<bool>| {
        let pane = col().w(400.0).h(300.0).padding(20.0).child(page("code", 200.0, 100.0));
        if *shown { pane } else { col().w(400.0).h(300.0) }
    }, (400.0, 300.0), Env::new(false, 2.0));
    rt.frame(0.016);
    assert_eq!(drawn(&rt), [("code".to_string(), [40.0, 40.0, 400.0, 200.0])], "device pixels at scale 2");
    rt.state = false;
    rt.invalidate();
    rt.frame(0.016);
    assert!(drawn(&rt).is_empty(), "gone with its element");
}

#[test]
fn a_web_surface_half_out_of_its_clipping_parent_is_cut_to_it() {
    // the clipping parent inside the root, which takes the window's size whatever its own
    let mut rt = Runtime::new((), |_: &(), _: &mut Cx<()>| col().child(col().w(300.0).h(100.0).clip_rounded(0.0).child(page("code", 300.0, 400.0))), (300.0, 300.0), Env::new(false, 1.0));
    rt.frame(0.016);
    assert_eq!(drawn(&rt), [("code".to_string(), [0.0, 0.0, 300.0, 100.0])]);
}

/// A frame that copies an unchanged branch from the last paint, as a build without debug assertions does (a debug
/// build paints it again and checks the copy), still gives the web view in that branch.
#[test]
fn a_web_surface_in_a_branch_the_next_frame_keeps_from_the_last_is_still_drawn() {
    let view = |n: &u32, _: &mut Cx<u32>| col().child(text(n.to_string())).child(col().child(page("code", 200.0, 100.0)));
    let mut rt = Runtime::new(0, view, (400.0, 300.0), Env::new(false, 1.0));
    rt.frame(0.016);
    let first = drawn(&rt);
    assert_eq!(first.len(), 1, "drawn");
    rt.state = 1;
    rt.invalidate();
    rt.frame(0.032);
    assert_eq!(drawn(&rt), first, "drawn again when only the text beside it changed");
}

#[test]
fn a_web_surface_scrolled_out_of_its_viewport_gives_none_and_scrolled_in_its_rect() {
    // A 100 pt viewport whose page is under 150 pt of other content.
    let view = |_: &(), _: &mut Cx<()>| col().size(200.0, 100.0).scroll(ScrollSpec { stick_bottom: false })
        .child(el().size(200.0, 150.0)).child(page("code", 200.0, 50.0));
    let mut rt = Runtime::new((), view, (200.0, 100.0), Env::new(false, 1.0));
    rt.frame(0.016);
    assert!(drawn(&rt).is_empty(), "below the viewport");
    rt.wheel(100.0, 50.0, -100.0);
    rt.frame(1.0 / 120.0);
    assert_eq!(drawn(&rt), [("code".to_string(), [0.0, 50.0, 200.0, 50.0])], "scrolled to the end");
}

#[test]
fn a_view_asked_warm_is_asked_once_by_its_id_its_last_page_kept_oldest_first() {
    warm(WebSurface::new("code:a", "http://127.0.0.1:4000/"));
    warm(WebSurface::new("code:a", "http://127.0.0.1:4001/"));
    warm(WebSurface::new("code:b", "http://127.0.0.1:4000/"));
    let ids: Vec<(String, String)> = warm_waiting().into_iter().filter(|s| s.id == "code:a" || s.id == "code:b").map(|s| (s.id, s.url)).collect();
    assert_eq!(ids, [("code:a".to_string(), "http://127.0.0.1:4001/".to_string()), ("code:b".into(), "http://127.0.0.1:4000/".into())]);
    assert_eq!(warm_waiting().iter().filter(|s| s.id == "code:a").count(), 1, "looking takes nothing");
}

#[test]
fn a_view_closed_before_it_is_made_is_not_made_and_may_be_asked_again() {
    warm(WebSurface::new("code:c", "http://127.0.0.1:4000/"));
    warm(WebSurface::new("code:d", "http://127.0.0.1:4000/"));
    close("code:c");
    close("code:c");
    assert!(warm_waiting().iter().all(|s| s.id != "code:c") && warm_waiting().iter().any(|s| s.id == "code:d"));
    warm(WebSurface::new("code:c", "http://127.0.0.1:4002/"));
    assert!(warm_waiting().iter().any(|s| s.id == "code:c" && s.url.ends_with(":4002/")));
}
