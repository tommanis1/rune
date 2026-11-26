//! Views asked warm (`web_surface::warm`): each asked once by its id, the first ask kept, oldest first, until a frame
//! makes them (Windows).
use rune::web_surface::{warm, warm_waiting};
use rune::WebSurface;

#[test]
fn a_view_asked_warm_is_asked_once_by_its_id_oldest_first() {
    assert!(warm_waiting().is_empty());
    warm(WebSurface::new("code:a", "http://127.0.0.1:4000/"));
    warm(WebSurface::new("code:a", "http://127.0.0.1:4001/"));
    warm(WebSurface::new("code:b", "http://127.0.0.1:4000/"));
    let ids: Vec<(String, String)> = warm_waiting().into_iter().map(|s| (s.id, s.url)).collect();
    assert_eq!(ids, [("code:a".to_string(), "http://127.0.0.1:4000/".to_string()), ("code:b".into(), "http://127.0.0.1:4000/".into())]);
    assert_eq!(warm_waiting().len(), 2, "looking takes nothing");
}
