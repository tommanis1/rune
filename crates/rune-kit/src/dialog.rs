//! Modal surface; focus, dismissal and background inertness belong to Rune. Whether it's open is
//! the app's; its focus lifecycle is Rune's modal stack (`runtime/input/modal_focus.rs`), as
//! Desktop's dialog stack has it (`ui/src/context/dialog-machine.ts`): the top dialog holds the
//! trap, opens on its content and hands focus back to where it was before it opened.
use rune::{El, TextStyle, col, el, row, text};
use crate::{ControlSize, IconButton, IconButtonVariant, Kit, shadows};

/// How tall the panel is: the standard 368 points, its content's height, or the window's.
#[derive(Clone, Copy, PartialEq)]
enum Height { Standard, Fit, Fill }

pub struct Dialog {
    key: String,
    title: String,
    description: Option<String>,
    body: Vec<El>,
    open: bool,
    outside: bool,
    width: f32,
    height: Height,
    close: Option<Box<dyn FnOnce(El) -> El>>,
    button: Option<Box<dyn FnOnce(El) -> El>>,
}
impl Dialog {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Self {
        Self { key: key.into(), title: title.into(), description: None, body: Vec::new(), open: false,
            outside: true, width: 480.0, height: Height::Standard, close: None, button: None }
    }
    pub fn open(mut self, open: bool) -> Self { self.open = open; self }
    pub fn description(mut self, description: impl Into<String>) -> Self { self.description = Some(description.into()); self }
    pub fn child(mut self, body: El) -> Self { self.body.push(body); self }
    pub fn width(mut self, width: f32) -> Self { self.width = width; self }
    /// Sizes the panel to its header and body instead of the standard 368 point height, for
    /// short dialogs such as a confirmation. Content taller than the window isn't scrolled, so
    /// put a scroll view in the body if it can grow.
    pub fn fit(mut self) -> Self { self.height = Height::Fit; self }
    /// Makes the panel as tall as the window less the layer's 16 point margin, for content that
    /// can be long, such as a log or a whole file. The body takes what the header leaves: give
    /// it one scroll view with `.grow(1.0)`, and the header and its Close stay at the top while
    /// the body scrolls. The panel follows the window's height when the window is resized.
    pub fn fill(mut self) -> Self { self.height = Height::Fill; self }
    pub fn click_outside(mut self, close: bool) -> Self { self.outside = close; self }
    pub fn on_close<S: 'static>(mut self, f: impl Fn(&mut S) + Clone + 'static) -> Self {
        let button = f.clone();
        self.button = Some(Box::new(move |e| e.on_press(button)));
        // The policy is applied at build time, regardless of builder call order.
        self.close = Some(Box::new(move |e| e.modal(true, f)));
        self
    }
    pub fn build(self, k: &Kit, layer: &mut Vec<El>) {
        if !self.open { return; }
        let Some(close) = self.close else { return; };
        let mut dismiss = IconButton::new(k.glyph.close).variant(IconButtonVariant::Ghost)
            .control_size(ControlSize::Regular).label("Close").build(k).key("close");
        if let Some(button) = self.button { dismiss = button(dismiss); }
        dismiss = dismiss.size(20.0, 20.0).mt(-2.0).mr(-2.0);
        let mut title = col().grow(1.0).gap(4.0).child(text(self.title.clone())
            .font(if self.description.is_some() { TextStyle { size: 15.0, tracking: -0.13, ..k.ty.ui_medium }.lh(20.0) }
                else { k.ty.ui_medium.lh(16.0) }).color(k.c.text_base));
        if let Some(description) = self.description.clone() {
            title = title.child(text(description).font(k.ty.ui.lh(20.0)).color(k.c.text_muted));
        }
        let body = col().key("body").w_full().children(self.body);
        let (panel, body) = match self.height {
            Height::Standard => (col().h(368.0), body.grow(1.0)),
            Height::Fit => (col(), body),
            Height::Fill => (col().h_full().min_h(0.0), body.grow(1.0).min_h(0.0)),
        };
        let panel = panel.description(self.description.unwrap_or_default());
        let panel = shadows(k, panel.key(format!("{}-dialog", self.key)).role("dialog").label(self.title.clone())
            .w_full().max_w(self.width).radius(6.0).fill(k.c.layer_01)
            .child(row().key("header").w_full().padding(16.0).items_start().child(title).child(dismiss))
            .child(body)
            .token_motion(k.motion.overlay), &k.elevation.overlay);
        let panel = close(panel).modal_click_outside(self.outside);
        layer.push(el().key(format!("{}-scrim", self.key)).absolute(0.0, 0.0).w_full().h_full()
            .fill(k.c.scrim).token_motion(k.motion.overlay).a11y_hidden());
        layer.push(el().key(format!("{}-layer", self.key)).absolute(0.0, 0.0).w_full().h_full().padding(16.0).center().child(panel));
    }
}
