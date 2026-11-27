//! Views asked warm (`web_surface::warm`): each asked once by its id, the last ask's page kept, oldest first, until a
//! frame makes them (Windows); one closed (`web_surface::close`) before that is not made. What a frame does with them
//! (views.rs: made hidden, moved to a new page, closed when not drawn, a close kept while drawn) runs on Windows only
//! and is not tested here.
use rune::web_surface::{close, warm, warm_waiting};
use rune::WebSurface;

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
