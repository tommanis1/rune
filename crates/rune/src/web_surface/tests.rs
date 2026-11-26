use super::*;
use crate::runtime::Runtime;

#[test]
fn only_pages_on_127_0_0_1_load() {
    for ok in ["http://127.0.0.1:3000/", "http://127.0.0.1:3000/?folder=/x&tkn=a", "https://127.0.0.1/", "http://127.0.0.1", "about:blank"] {
        assert!(loopback(ok), "{ok}");
    }
    for no in ["http://localhost:3000/", "http://127.0.0.1.evil.com/", "http://evil.com/?h=127.0.0.1", "file:///etc/passwd", "http://127.0.0.1:/", "http://127.0.0.1:80x/", "http://x@evil.com/", "javascript:alert(1)", "http://10.0.0.1:3000/"] {
        assert!(!loopback(no), "{no}");
    }
}

#[test]
fn a_view_shows_only_the_part_of_its_box_inside_its_clip() {
    assert_eq!(visible([10.0, 10.0, 110.0, 60.0], crate::render::NO_CLIP), Some([10.0, 10.0, 100.0, 50.0]));
    assert_eq!(visible([10.0, 10.0, 110.0, 60.0], [0.0, 30.0, 50.0, 100.0]), Some([10.0, 30.0, 40.0, 30.0]));
    assert_eq!(visible([10.0, 10.0, 110.0, 60.0], [200.0, 0.0, 300.0, 100.0]), None);
}

fn page(id: &str, w: f32, h: f32) -> crate::El {
    crate::el().size(w, h).web_surface(WebSurface::new(id, "http://127.0.0.1:4000/"))
}

#[test]
fn each_drawn_web_surface_gives_its_rect_and_one_scrolled_out_or_gone_gives_none() {
    let mut rt = Runtime::new(true, |shown: &bool, _: &mut crate::Cx<bool>| {
        let pane = crate::col().w(400.0).h(300.0).padding(20.0).child(page("code", 200.0, 100.0));
        if *shown { pane } else { crate::col().w(400.0).h(300.0) }
    }, (400.0, 300.0), crate::Env::new(false, 2.0));
    rt.frame(0.016);
    assert_eq!(rt.webs.len(), 1);
    assert_eq!(rt.webs[0].surface.id, "code");
    assert_eq!(rt.webs[0].rect, [40.0, 40.0, 400.0, 200.0], "device pixels at scale 2");
    rt.state = false;
    rt.invalidate();
    rt.frame(0.016);
    assert!(rt.webs.is_empty(), "gone with its element");
}

#[test]
fn a_web_surface_half_out_of_its_clipping_parent_is_cut_to_it() {
    let mut rt = Runtime::new((), |_: &(), _: &mut crate::Cx<()>| crate::col().w(300.0).h(100.0).clip_rounded(0.0).child(page("code", 300.0, 400.0)), (300.0, 300.0), crate::Env::new(false, 1.0));
    rt.frame(0.016);
    assert_eq!(rt.webs.len(), 1);
    assert_eq!(rt.webs[0].rect, [0.0, 0.0, 300.0, 100.0]);
}

#[test]
fn a_view_asked_warm_is_asked_once_until_taken() {
    warm(WebSurface::new("code:a", "http://127.0.0.1:4000/"));
    warm(WebSurface::new("code:a", "http://127.0.0.1:4001/"));
    warm(WebSurface::new("code:b", "http://127.0.0.1:4000/"));
    assert_eq!(warm_waiting().len(), 2);
    let ids: Vec<(String, String)> = take_warm().into_iter().map(|s| (s.id, s.url)).collect();
    assert_eq!(ids, [("code:a".to_string(), "http://127.0.0.1:4000/".to_string()), ("code:b".into(), "http://127.0.0.1:4000/".into())]);
    assert!(take_warm().is_empty() && warm_waiting().is_empty());
}
