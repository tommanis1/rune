//! The window's WebView2 views (wry), one per `WebSurface::id`, moved to each frame's rects and hidden when not drawn;
//! one asked warm made hidden before its first draw, or moved to its page if made; one asked closed dropped at the
//! first frame that does not draw it.

use super::{close, loopback, post, take_closing, take_warm, WebDraw};
use std::collections::HashMap;
use std::sync::Weak;
use winit::window::Window;
use wry::dpi::{PhysicalPosition, PhysicalSize};

/// A live view and the page it was last told to show.
struct View {
    web: wry::WebView,
    url: String,
    shown: bool,
}

/// The views of one window, kept while it lives so a pane hidden by a tab keeps its page.
#[derive(Default)]
pub(crate) struct Views {
    views: HashMap<String, View>,
    context: Option<wry::WebContext>,
    failed: HashMap<String, String>,
}

fn bounds(rect: [f32; 4]) -> wry::Rect {
    let [x, y, w, h] = rect.map(|v| v.round());
    wry::Rect { position: PhysicalPosition::new(x as i32, y as i32).into(), size: PhysicalSize::new(w.max(1.0) as u32, h.max(1.0) as u32).into() }
}

impl Views {
    /// Makes the window's views match DRAWS: new ones built, drawn ones moved and shown, the rest hidden.
    pub(crate) fn update(&mut self, window: &std::sync::Arc<Window>, draws: &[WebDraw]) {
        for id in take_closing() {
            if draws.iter().any(|d| d.surface.id == id) {
                close(&id);
            } else {
                self.views.remove(&id);
                self.failed.remove(&id);
            }
        }
        let mut warm = Vec::new();
        for s in take_warm().into_iter().filter(|s| !self.failed.contains_key(&s.id)) {
            match self.views.get_mut(&s.id) {
                Some(v) if v.url != s.url && loopback(&s.url) => {
                    if v.web.load_url(&s.url).is_ok() {
                        v.url = s.url.clone();
                    }
                }
                Some(_) => {}
                None => warm.push(s),
            }
        }
        for s in warm {
            let d = WebDraw { surface: std::rc::Rc::new(s), rect: [0.0, 0.0, 1.0, 1.0] };
            match self.build(window, &d, false) {
                Ok(web) => {
                    self.views.insert(d.surface.id.clone(), View { web, url: d.surface.url.clone(), shown: false });
                }
                Err(e) => {
                    self.failed.insert(d.surface.id.clone(), e.clone());
                    post(&d.surface.id, format!("{{\"kind\":\"failed\",\"text\":{}}}", json_string(&e)));
                }
            }
        }
        for d in draws {
            let s = &d.surface;
            match self.views.get_mut(&s.id) {
                Some(v) => {
                    if v.url != s.url && loopback(&s.url) && v.web.load_url(&s.url).is_ok() {
                        v.url = s.url.clone();
                    }
                    let _ = v.web.set_bounds(bounds(d.rect));
                    if !v.shown {
                        let _ = v.web.set_visible(true);
                        v.shown = true;
                    }
                }
                None if !self.failed.contains_key(&s.id) => match self.build(window, d, true) {
                    Ok(web) => {
                        self.views.insert(s.id.clone(), View { web, url: s.url.clone(), shown: true });
                    }
                    Err(e) => {
                        self.failed.insert(s.id.clone(), e.clone());
                        post(&s.id, format!("{{\"kind\":\"failed\",\"text\":{}}}", json_string(&e)));
                    }
                },
                None => {}
            }
        }
        for (id, v) in &mut self.views {
            if v.shown && !draws.iter().any(|d| d.surface.id == *id) {
                let _ = v.web.set_visible(false);
                v.shown = false;
            }
        }
    }

    fn build(&mut self, window: &std::sync::Arc<Window>, d: &WebDraw, visible: bool) -> Result<wry::WebView, String> {
        let s = &d.surface;
        if !loopback(&s.url) {
            return Err(format!("not a loopback page: {}", s.url));
        }
        let context = self.context.get_or_insert_with(|| wry::WebContext::new(std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("rune-webview"))));
        let id = s.id.clone();
        let wake: Weak<Window> = std::sync::Arc::downgrade(window);
        wry::WebViewBuilder::new_with_web_context(context)
            .with_url(&s.url)
            .with_initialization_script(&s.script)
            .with_bounds(bounds(d.rect))
            .with_visible(visible)
            .with_navigation_handler(|url| loopback(&url))
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_ipc_handler(move |req| {
                post(&id, req.into_body());
                if let Some(w) = wake.upgrade() {
                    w.request_redraw();
                }
            })
            .build_as_child(window.as_ref())
            .map_err(|e| e.to_string())
    }
}

/// TEXT as a JSON string literal.
fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
