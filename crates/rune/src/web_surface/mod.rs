//! Web views in a pane: `El::web_surface` keeps one native web view clipped to the element's rect.
//! Windows draws it with WebView2 through wry (feature `web`); elsewhere the element shows nothing.
//! Only loopback pages load: `http://127.0.0.1:PORT/...`; any other navigation is refused.

#[cfg(test)]
mod tests;
#[cfg(all(target_os = "windows", feature = "web"))]
pub(crate) mod views;

use std::rc::Rc;
use std::sync::Mutex;

/// What a pane shows: its page, the script run before the page's own, and a stable id that keeps one view across frames.
#[derive(Clone, Debug, PartialEq)]
pub struct WebSurface {
    pub id: String,
    pub url: String,
    pub script: String,
}

impl WebSurface {
    /// A view named ID showing URL.
    pub fn new(id: impl Into<String>, url: impl Into<String>) -> Self {
        Self { id: id.into(), url: url.into(), script: String::new() }
    }

    /// JavaScript run in each page before its own scripts.
    pub fn script(mut self, js: impl Into<String>) -> Self {
        self.script = js.into();
        self
    }
}

/// One view this frame: its surface and its visible rect in device pixels (x, y, width, height).
#[derive(Clone, Debug)]
pub(crate) struct WebDraw {
    pub surface: Rc<WebSurface>,
    pub rect: [f32; 4],
}

/// Whether URL is a page on 127.0.0.1 (http or https, any port), the only origin a view loads.
pub fn loopback(url: &str) -> bool {
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"));
    let Some(rest) = rest else { return url == "about:blank" };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let name = host.rsplit_once('@').map_or(host, |(_, h)| h);
    match name.split_once(':') {
        Some((h, port)) => h == "127.0.0.1" && !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()),
        None => name == "127.0.0.1",
    }
}

/// The part of the box EDGES (x0, y0, x1, y1) inside CLIP (the same), as x, y, width, height; None when nothing shows.
pub(crate) fn visible(edges: [f32; 4], clip: [f32; 4]) -> Option<[f32; 4]> {
    let (x0, y0) = (edges[0].max(clip[0]), edges[1].max(clip[1]));
    let (x1, y1) = (edges[2].min(clip[2]), edges[3].min(clip[3]));
    (x1 - x0 >= 1.0 && y1 - y0 >= 1.0).then(|| [x0, y0, x1 - x0, y1 - y0])
}

/// Views asked to be made before any frame draws them, oldest first.
static WARM: Mutex<Vec<WebSurface>> = Mutex::new(Vec::new());

/// SURFACE's view made now, hidden, its page loading: the first frame that draws it only moves and shows it. Asked
/// again for a view made already, it is moved to SURFACE's page if that is another; asked again before it is made,
/// the last ask's page is the one made. A close asked of it before is called off.
pub fn warm(surface: WebSurface) {
    CLOSING.lock().unwrap_or_else(|e| e.into_inner()).retain(|c| *c != surface.id);
    let mut w = WARM.lock().unwrap_or_else(|e| e.into_inner());
    match w.iter_mut().find(|s| s.id == surface.id) {
        Some(s) => *s = surface,
        None => w.push(surface),
    }
}

/// The views asked warm and not made yet, oldest first.
pub fn warm_waiting() -> Vec<WebSurface> {
    WARM.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg_attr(not(all(target_os = "windows", feature = "web")), allow(dead_code))]
pub(crate) fn take_warm() -> Vec<WebSurface> {
    std::mem::take(&mut *WARM.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Views to close, by id, oldest first.
static CLOSING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// View ID closed at the first frame that does not draw it, its page and its connections let go; one asked warm and
/// not made yet is not made. A later draw or warm makes it again.
pub fn close(id: &str) {
    WARM.lock().unwrap_or_else(|e| e.into_inner()).retain(|s| s.id != id);
    let mut c = CLOSING.lock().unwrap_or_else(|e| e.into_inner());
    if !c.iter().any(|x| x == id) {
        c.push(id.to_string());
    }
}

#[cfg_attr(not(all(target_os = "windows", feature = "web")), allow(dead_code))]
pub(crate) fn take_closing() -> Vec<String> {
    std::mem::take(&mut *CLOSING.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Messages pages posted with `window.ipc.postMessage`, by view id, oldest first.
static INBOX: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Takes the messages pages posted since the last call, each with its view's id.
pub fn take_messages() -> Vec<(String, String)> {
    std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg_attr(not(all(target_os = "windows", feature = "web")), allow(dead_code))]
pub(crate) fn post(id: &str, body: String) {
    INBOX.lock().unwrap_or_else(|e| e.into_inner()).push((id.to_string(), body));
}

impl crate::El {
    /// Shows SURFACE's page in a native web view kept on this element's rect, clipped as the element is.
    pub fn web_surface(mut self, surface: WebSurface) -> Self {
        self.cold_mut().web = Some(Rc::new(surface));
        self
    }
}

impl<S: 'static> crate::Runtime<S> {
    /// The web views this frame draws: each surface and its visible rect in device pixels.
    pub fn web_surfaces(&self) -> Vec<(WebSurface, [f32; 4])> {
        self.webs.iter().map(|d| ((*d.surface).clone(), d.rect)).collect()
    }
}
