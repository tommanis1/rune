//! Native Rune PDF viewer widget: GPU-rendered pages (`rune::Pixels`), crisp HiDPI zoom,
//! text selection (char drag, double-click word, triple-click line), floating selection bar,
//! `Alt+drag` / `▢ Area` region comments, Zotero-style highlight & area quads with clickable
//! comment pips, full-document `Ctrl+F` search, page jumper, and internal PDF links.
//!
//! Because everything renders inside Rune's own element tree (zero WebView2 / zero `pdf.js`),
//! app overlays like `yaaihh`'s native `ask::cm-box` (speech-to-text, `@mentions`, spellcheck)
//! float directly on top of the PDF across Windows, Linux, macOS, and Android.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use rune::{Color, Cursor, Drag, El, Key, KeyEvent, LiveText, Mods, Phase, ScrollPos, ScrollSpec, TextEdit, Tx, WheelEvent, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextInput};

use crate::doc::{PageMeta, PdfDoc, PdfLinkTarget, SearchHit, SelectionGeometry};
use crate::render::PageCache;

/// Vertical spacing between rendered PDF pages in logical points.
const PAGE_GAP: f32 = 14.0;
/// Outer padding around the scrollable page stack.
const STACK_PAD: f32 = 16.0;
/// Bottom toolbar height.
const TOOLS_H: f32 = 36.0;
/// Minimum/maximum custom zoom factor.
const MIN_ZOOM: f32 = 0.5;
const MAX_ZOOM: f32 = 3.5;

/// Standard Zotero-compatible highlight color presets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PdfColorPreset {
    #[default]
    Yellow,
    Red,
    Green,
    Blue,
}

impl PdfColorPreset {
    pub const ALL: [Self; 4] = [Self::Yellow, Self::Red, Self::Green, Self::Blue];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Yellow => "yellow",
            Self::Red => "red",
            Self::Green => "green",
            Self::Blue => "blue",
        }
    }

    pub fn from_name(s: &str) -> Self {
        match s {
            "red" | "pink" => Self::Red,
            "green" => Self::Green,
            "blue" => Self::Blue,
            _ => Self::Yellow,
        }
    }

    pub fn color(self) -> Color {
        match self {
            Self::Yellow => Color { r: 1.0, g: 0.66, b: 0.0, a: 1.0 },
            Self::Red => Color { r: 0.96, g: 0.14, b: 0.14, a: 1.0 },
            Self::Green => Color { r: 0.11, g: 0.64, b: 0.04, a: 1.0 },
            Self::Blue => Color { r: 0.03, g: 0.39, b: 0.79, a: 1.0 },
        }
    }
}

/// Geometry of a saved annotation rendered on top of a PDF page.
#[derive(Clone, Debug, PartialEq)]
pub enum PdfMarkKind {
    /// Highlighted text runs in PDF bottom-left user space `[x1, y1, x2, y2]`.
    Text { rects_pdf: Vec<[f32; 4]> },
    /// Rectangular region in PDF bottom-left user space `[x1, y1, x2, y2]`.
    Area { rect_pdf: [f32; 4] },
}

/// An external highlight or area annotation displayed on top of the PDF.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfMark {
    /// Stable note identifier (used to key its Rune element `pdf-mark-{id}` for overlay anchoring).
    pub id: String,
    /// 1-based page number.
    pub page: usize,
    /// Highlight color (full opacity; the viewer applies multiply-like tint alpha automatically).
    pub color: Color,
    /// Highlight geometry.
    pub kind: PdfMarkKind,
    /// Whether this mark has a written comment (renders a clickable comment pip at its top-right).
    pub has_comment: bool,
    /// Whether this mark is currently active / focused.
    pub focused: bool,
    /// Short tooltip / preview string for the comment pip.
    pub tooltip: String,
}

/// Payload emitted when the user highlights or comments on a text selection.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfTextPick {
    pub page: usize,
    pub quote: String,
    pub before: String,
    pub after: String,
    pub rects_pdf: Vec<[f32; 4]>,
    pub rects_pt: Vec<[f32; 4]>,
    pub color: PdfColorPreset,
}

/// Payload emitted when the user drags an area box (`Alt+drag` or `▢ Area` mode).
#[derive(Clone, Debug, PartialEq)]
pub struct PdfAreaPick {
    pub page: usize,
    pub quote: String,
    pub area_pdf: [f32; 4],
    pub area_pt: [f32; 4],
}

/// Events emitted by the native PDF viewer to the host Rune application.
#[derive(Clone, Debug, PartialEq)]
pub enum PdfAction {
    /// User clicked a color dot in the floating selection bar (quick highlight without opening a comment box).
    Highlight(PdfTextPick),
    /// User clicked `Comment` in the floating selection bar.
    CommentSelection(PdfTextPick),
    /// User dragged an area box on a page.
    AreaSelected(PdfAreaPick),
    /// User clicked an existing saved highlight, area box, or comment pip.
    MarkPressed { id: String, page: usize },
    /// User clicked an external URI link inside the PDF.
    LinkUri(String),
    /// The primary visible page changed (1-based).
    PageChanged(usize),
}

/// Zoom mode of the PDF viewer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ZoomMode {
    /// Scale pages to fit the viewport's inner width cleanly.
    #[default]
    FitWidth,
    /// Explicit scale multiplier (1.0 = 100% at 72pt = 72 logical px).
    Custom(f32),
}

/// Active text selection on a single page.
#[derive(Clone, Debug)]
pub struct ActiveSelection {
    pub page: usize,
    pub anchor: usize,
    pub head: usize,
    pub dragging: bool,
    pub geom: SelectionGeometry,
}

/// Active rubberband drag for an area comment.
#[derive(Clone, Debug)]
struct ActiveAreaDrag {
    page: usize,
    start_pt: [f32; 2],
    cur_pt: [f32; 2],
}

#[derive(Clone, Copy, Debug, Default)]
struct ScrollTrack {
    y: f32,
    viewport_w: f32,
    viewport_h: f32,
}

/// Persistent per-pane state for a native Rune PDF viewer.
pub struct PdfViewState {
    /// Loaded PDF document (if parsed).
    pub doc: Option<Arc<PdfDoc>>,
    /// Logical identity of the loaded document (e.g. canonical path) so refreshes preserve zoom & page.
    pub source_key: String,
    /// Current zoom mode (`FitWidth` or `Custom(scale)`).
    pub zoom: ZoomMode,
    /// Last observed display scale factor (HiDPI multiplier, e.g. 1.0, 1.25, 1.5, 2.0).
    pub hidpi: f32,
    /// 1-based current page number.
    pub current_page: usize,
    /// Active text selection, if any.
    pub selection: Option<ActiveSelection>,
    /// Whether single-drag draws an area box instead of selecting text.
    pub area_mode: bool,
    area_drag: Option<ActiveAreaDrag>,
    /// Inline Find bar state.
    pub find_open: bool,
    pub find_edit: TextEdit,
    pub find_query: String,
    pub find_hits: Vec<SearchHit>,
    pub find_idx: usize,
    /// Inline page-number jump state.
    pub goto_open: bool,
    pub goto_edit: TextEdit,
    /// Pending scroll-to-mark / scroll-to-page target flushed on next interaction/layout.
    pending_scroll_mark: Option<String>,
    pending_scroll_page: Option<usize>,
    /// Latest viewport layout rect `[x, y, w, h]` in window points.
    pub viewport_rect: [f32; 4],
    /// Live scroll offset shared with Rune's `on_scroll_offset` hook.
    scroll: Arc<Mutex<ScrollTrack>>,
    /// Bounded LRU page raster cache (shared with `on_scroll_offset` so scrolling renders newly visible pages with zero full-view rebuilds).
    pub cache: Arc<Mutex<PageCache>>,
    /// Last computed primary visible page (updated during scroll without full view rebuilds).
    visible_page: Arc<std::sync::atomic::AtomicUsize>,
    /// Live page indicator text (`"p. 3 / 23"`) updated directly during scroll with zero view rebuilds.
    page_label: LiveText,
}

impl Default for PdfViewState {
    fn default() -> Self {
        Self {
            doc: None,
            source_key: String::new(),
            zoom: ZoomMode::FitWidth,
            hidpi: 1.5,
            current_page: 1,
            selection: None,
            area_mode: false,
            area_drag: None,
            find_open: false,
            find_edit: TextEdit::default(),
            find_query: String::new(),
            find_hits: Vec::new(),
            find_idx: 0,
            goto_open: false,
            goto_edit: TextEdit::default(),
            pending_scroll_mark: None,
            pending_scroll_page: None,
            viewport_rect: [0.0, 0.0, 820.0, 700.0],
            scroll: Arc::new(Mutex::new(ScrollTrack { y: 0.0, viewport_w: 820.0, viewport_h: 700.0 })),
            cache: Arc::new(Mutex::new(PageCache::default())),
            visible_page: Arc::new(std::sync::atomic::AtomicUsize::new(1)),
            page_label: LiveText::new("p. 1 / 1"),
        }
    }
}

impl std::fmt::Debug for PdfViewState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfViewState")
            .field("source_key", &self.source_key)
            .field("doc", &self.doc)
            .field("zoom", &self.zoom)
            .field("current_page", &self.current_page)
            .finish()
    }
}

impl PdfViewState {
    /// Load or replace the displayed PDF document. Keeping the same `source_key` preserves zoom and scroll position.
    pub fn set_doc(&mut self, source_key: impl Into<String>, doc: Arc<PdfDoc>) {
        let key = source_key.into();
        let same = self.source_key == key;
        let same_id = self.doc.as_ref().is_some_and(|d| d.id == doc.id);
        if same && same_id {
            return;
        }
        self.source_key = key;
        let pages = doc.page_count().max(1);
        self.doc = Some(doc);
        if !same {
            self.current_page = 1;
            self.zoom = ZoomMode::FitWidth;
            self.selection = None;
            self.area_drag = None;
            self.area_mode = false;
            self.find_hits.clear();
            self.find_idx = 0;
            if let Ok(mut s) = self.scroll.lock() {
                s.y = 0.0;
            }
        } else {
            self.current_page = self.current_page.clamp(1, pages);
            self.selection = None;
            self.area_drag = None;
        }
        if !self.find_query.is_empty() {
            self.run_search();
        }
    }

    /// Clear any loaded document and release cached pixels.
    pub fn clear(&mut self) {
        self.doc = None;
        self.source_key.clear();
        self.selection = None;
        self.area_drag = None;
        self.find_hits.clear();
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
    }

    /// Most recently observed 1-based page number.
    pub fn active_page(&self) -> usize {
        self.visible_page.load(std::sync::atomic::Ordering::Relaxed).max(1)
    }

    /// Key used for the outer scroll viewport element.
    pub fn viewport_key(viewer_id: &str) -> String {
        format!("{viewer_id}-scroll")
    }

    /// Key used for a 1-based page container element.
    pub fn page_key(viewer_id: &str, page_1based: usize) -> String {
        format!("{viewer_id}-p-{page_1based}")
    }

    /// Key used for a saved mark's anchor element (so overlays like `yaaihh`'s `cm-box` can anchor directly to it).
    pub fn mark_key(viewer_id: &str, mark_id: &str) -> String {
        format!("{viewer_id}-mark-{mark_id}")
    }

    /// Effective logical display scale for a page given the current viewport width.
    pub fn display_scale(&self, page: &PageMeta) -> f32 {
        match self.zoom {
            ZoomMode::Custom(s) => s.clamp(MIN_ZOOM, MAX_ZOOM),
            ZoomMode::FitWidth => {
                let vw = self.scroll_track().viewport_w.max(self.viewport_rect[2]).max(320.0);
                let avail = (vw - STACK_PAD * 2.0 - 20.0).max(200.0);
                (avail / page.width_pt.max(1.0)).clamp(MIN_ZOOM, MAX_ZOOM)
            }
        }
    }

    /// Nominal zoom percentage shown in the bottom bar (based on current page).
    pub fn zoom_percent(&self) -> u32 {
        let Some(doc) = &self.doc else { return 100 };
        let page = doc.page_meta(self.current_page.saturating_sub(1)).or_else(|| doc.page_meta(0));
        let scale = page.map_or(1.0, |p| self.display_scale(p));
        (scale * 100.0).round() as u32
    }

    pub fn zoom_in(&mut self) {
        let cur = self.effective_scale();
        self.zoom = ZoomMode::Custom((cur * 1.15).clamp(MIN_ZOOM, MAX_ZOOM));
    }

    pub fn zoom_out(&mut self) {
        let cur = self.effective_scale();
        self.zoom = ZoomMode::Custom((cur / 1.15).clamp(MIN_ZOOM, MAX_ZOOM));
    }

    pub fn toggle_fit_width(&mut self) {
        self.zoom = match self.zoom {
            ZoomMode::FitWidth => ZoomMode::Custom(1.0),
            ZoomMode::Custom(_) => ZoomMode::FitWidth,
        };
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
        self.area_drag = None;
    }

    /// Request scrolling to a 1-based page number on the next build/tx.
    pub fn request_page(&mut self, page_1based: usize) {
        if let Some(doc) = &self.doc {
            let p = page_1based.clamp(1, doc.page_count().max(1));
            self.current_page = p;
            self.pending_scroll_page = Some(p);
        }
    }

    /// Request scrolling to a saved mark on `page_1based`.
    pub fn request_mark(&mut self, page_1based: usize, mark_id: impl Into<String>) {
        self.request_page(page_1based);
        self.pending_scroll_mark = Some(mark_id.into());
    }

    /// Drain any pending scroll request into `tx` (called from `on_layout_tx` or button handlers).
    pub fn flush_scroll(&mut self, viewer_id: &str, tx: &mut Tx) {
        let vp = Self::viewport_key(viewer_id);
        if let Some(mid) = self.pending_scroll_mark.take() {
            tx.scroll_center_in(vp, Self::mark_key(viewer_id, &mid));
            self.pending_scroll_page = None;
        } else if let Some(p) = self.pending_scroll_page.take() {
            tx.scroll_into_view_in(vp, Self::page_key(viewer_id, p));
        }
    }

    /// Re-run full-document search for the current `find_edit` text.
    pub fn run_search(&mut self) {
        self.find_query = self.find_edit.text.trim().to_string();
        self.find_hits = match &self.doc {
            Some(doc) if !self.find_query.is_empty() => doc.search(&self.find_query),
            _ => Vec::new(),
        };
        self.find_idx = 0;
        if let Some(hit) = self.find_hits.first() {
            self.current_page = hit.page;
            self.pending_scroll_page = Some(hit.page);
        }
    }

    /// Advance search cursor forward or backward.
    pub fn step_search(&mut self, back: bool, viewer_id: &str, tx: &mut Tx) {
        if self.find_hits.is_empty() {
            return;
        }
        let n = self.find_hits.len();
        self.find_idx = if back { (self.find_idx + n - 1) % n } else { (self.find_idx + 1) % n };
        let hit_page = self.find_hits[self.find_idx].page;
        self.current_page = hit_page;
        tx.scroll_into_view_in(Self::viewport_key(viewer_id), Self::page_key(viewer_id, hit_page));
    }

    fn effective_scale(&self) -> f32 {
        match self.zoom {
            ZoomMode::Custom(s) => s,
            ZoomMode::FitWidth => {
                let Some(doc) = &self.doc else { return 1.0 };
                let p = doc.page_meta(self.current_page.saturating_sub(1)).or_else(|| doc.page_meta(0));
                p.map_or(1.0, |m| self.display_scale(m))
            }
        }
    }

    fn scroll_track(&self) -> ScrollTrack {
        *self.scroll.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Compute the inclusive `[first_idx..=last_idx]` 0-based page range currently visible (plus overscan).
    fn visible_page_range(&self, doc: &PdfDoc) -> (usize, usize, usize) {
        let tr = self.scroll_track();
        let top = tr.y.max(0.0);
        let vh = tr.viewport_h.max(self.viewport_rect[3]).max(400.0);
        let bot = top + vh;
        let mid = top + vh * 0.35;
        let mut y = STACK_PAD;
        let mut first_vis: Option<usize> = None;
        let mut last_vis = 0usize;
        let mut mid_page = 0usize;
        for (idx, meta) in doc.pages().iter().enumerate() {
            let h = meta.height_pt * self.display_scale(meta);
            let y1 = y + h;
            if y1 >= top && y <= bot {
                if first_vis.is_none() {
                    first_vis = Some(idx);
                }
                last_vis = idx;
            }
            if mid >= y && mid <= y1 + PAGE_GAP {
                mid_page = idx;
            }
            y = y1 + PAGE_GAP;
        }
        let n = doc.page_count();
        let f = first_vis.unwrap_or(0).saturating_sub(1);
        let l = (last_vis + 2).min(n.saturating_sub(1));
        (f, l, mid_page + 1)
    }
}

/// Build the complete native Rune PDF viewer element for state `S`.
///
/// Matches Rune's immutable-view architecture: `s: &S` is read via `get`, while interactive
/// handlers mutate state via `state` (`fn(&mut S) -> &mut PdfViewState`).
///
/// - `viewer_id`: stable key prefix (e.g. `"view-pdf"` or `"files-pdf"`).
/// - `get`: immutable accessor into `S`.
/// - `state`: mutable accessor into `S` for pointer/keyboard/toolbar handlers.
/// - `marks`: saved highlights/area annotations to draw over the pages.
/// - `on_action`: callback invoked for highlights, comments, area selections, mark clicks, and links.
pub fn view<S: 'static>(
    s: &S,
    viewer_id: &str,
    get: fn(&S) -> &PdfViewState,
    state: fn(&mut S) -> &mut PdfViewState,
    marks: &[PdfMark],
    on_action: impl Fn(&mut S, PdfAction, &mut Tx) + 'static,
    k: &Kit,
) -> El {
    let on_action: Rc<dyn Fn(&mut S, PdfAction, &mut Tx)> = Rc::new(on_action);
    let vid = viewer_id.to_string();
    let vp_key = PdfViewState::viewport_key(viewer_id);

    let st = get(s);
    let Some(doc) = st.doc.clone() else {
        return col()
            .key(format!("{viewer_id}-loading"))
            .w_full()
            .grow(1.0)
            .center()
            .fill(k.c.bg_base)
            .child(text("Loading PDF…").font(k.ty.small).color(k.c.text_muted));
    };

    let (first_vis, last_vis, mid_page) = st.visible_page_range(&doc);
    let cur_page = if mid_page >= 1 && mid_page <= doc.page_count() && st.pending_scroll_page.is_none() {
        st.visible_page.store(mid_page, std::sync::atomic::Ordering::Relaxed);
        mid_page
    } else {
        st.current_page
    };
    let total_pages = doc.page_count();
    st.page_label.set(format!("p. {cur_page} / {total_pages}"));

    let hidpi = st.hidpi.clamp(1.0, 3.0);
    let active_sel = st.selection.clone();
    let active_area = st.area_drag.clone();
    let area_mode = st.area_mode;
    let find_open = st.find_open;
    let find_hits = st.find_hits.clone();
    let find_idx = st.find_idx;
    let zoom_pct = st.zoom_percent();
    let zoom_mode = st.zoom;
    let goto_open = st.goto_open;
    let scroll_shared = st.scroll.clone();
    let cache_shared = st.cache.clone();
    let vis_page_shared = st.visible_page.clone();
    let page_label_shared = st.page_label.clone();
    let goto_edit_snap = st.goto_edit.clone();
    let find_edit_snap = st.find_edit.clone();

    // Build vertical stack of pages (virtualized rendering: offscreen pages are lightweight white placeholders).
    let mut stack = col()
        .key(format!("{viewer_id}-pages"))
        .w_full()
        .center_y()
        .gap(PAGE_GAP)
        .padding(STACK_PAD);

    for idx in 0..total_pages {
        let page_num = idx + 1;
        let meta = &doc.pages()[idx];
        let scale = st.display_scale(meta);
        let disp_w = (meta.width_pt * scale).round().max(1.0);
        let disp_h = (meta.height_pt * scale).round().max(1.0);
        let pkey = PdfViewState::page_key(viewer_id, page_num);

        let is_visible = idx >= first_vis && idx <= last_vis;
        let mut page_box = el()
            .key(pkey)
            .w(disp_w)
            .h(disp_h)
            .fill(Color::WHITE)
            .border(1.0, k.c.border_weak)
            .radius(2.0)
            .cursor(if area_mode { Cursor::Pointer } else { Cursor::Text });

        // Every page gets a stable lightweight Pixels handle (0 GPU bytes until visible).
        // Visible pages enqueue background hayro rasterization immediately; scrolling enqueues newly
        // visible pages inside `on_scroll_offset` with zero full-view rebuilds!
        let pixels = {
            let mut c = st.cache.lock().unwrap_or_else(|e| e.into_inner());
            if is_visible {
                c.page_pixels(&doc, idx, scale * hidpi)
            } else {
                c.handle(doc.id, idx)
            }
        };
        page_box = page_box.child(
            el()
                .key(format!("{viewer_id}-bmp-{page_num}"))
                .pin(Some(0.0), Some(0.0), None, None)
                .w(disp_w)
                .h(disp_h)
                .pixels(&pixels),
        );

        {
            // 1. Search match highlights on this page.
            for (hi, hit) in find_hits.iter().enumerate() {
                if hit.page != page_num {
                    continue;
                }
                let is_cur = hi == find_idx;
                let fill = if is_cur {
                    Color { r: 1.0, g: 0.30, b: 0.0, a: 0.45 }
                } else {
                    Color { r: 1.0, g: 0.60, b: 0.02, a: 0.30 }
                };
                for (ri, r) in hit.rects_pt.iter().enumerate() {
                    let x = r[0] * scale;
                    let y = r[1] * scale;
                    let w = ((r[2] - r[0]) * scale).max(2.0);
                    let h = ((r[3] - r[1]) * scale).max(2.0);
                    page_box = page_box.child(
                        el()
                            .key(format!("{viewer_id}-hit-{hi}-{ri}"))
                            .pin(Some(x), Some(y), None, None)
                            .w(w)
                            .h(h)
                            .fill(fill)
                            .radius(2.0),
                    );
                }
            }

            // 2. Saved highlights & area boxes on this page (with keyed anchor elements for overlays!).
            for mark in marks.iter().filter(|m| m.page == page_num) {
                let mkey = PdfViewState::mark_key(viewer_id, &mark.id);
                let fill_alpha = if mark.focused { 0.42 } else { 0.28 };
                let tint = mark.color.alpha(fill_alpha);
                match &mark.kind {
                    PdfMarkKind::Text { rects_pdf } => {
                        for (ri, rpdf) in rects_pdf.iter().enumerate() {
                            let r = meta.pdf_rect_to_page_pt(*rpdf);
                            let x = r[0] * scale;
                            let y = r[1] * scale;
                            let w = ((r[2] - r[0]) * scale).max(4.0);
                            let h = ((r[3] - r[1]) * scale).max(4.0);
                            let mut q = el()
                                .key(if ri == 0 { mkey.clone() } else { format!("{mkey}-r{ri}") })
                                .pin(Some(x), Some(y), None, None)
                                .w(w)
                                .h(h)
                                .fill(tint)
                                .radius(2.0);
                            if mark.focused {
                                q = q.border(1.5, mark.color);
                            }
                            page_box = page_box.child(q);
                        }
                        if mark.has_comment
                            && let Some(first) = rects_pdf.first()
                        {
                            let r = meta.pdf_rect_to_page_pt(*first);
                            let px = (r[2] * scale - 5.0).clamp(0.0, disp_w - 10.0);
                            let py = (r[1] * scale - 5.0).clamp(0.0, disp_h - 10.0);
                            let mid = mark.id.clone();
                            let act = on_action.clone();
                            page_box = page_box.child(
                                el()
                                    .key(format!("{mkey}-pip"))
                                    .pin(Some(px), Some(py), None, None)
                                    .w(11.0)
                                    .h(11.0)
                                    .radius(6.0)
                                    .fill(mark.color)
                                    .border(1.5, Color::WHITE)
                                    .cursor(Cursor::Pointer)
                                    .help(mark.tooltip.clone())
                                    .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                                        act(s, PdfAction::MarkPressed { id: mid.clone(), page: page_num }, tx);
                                    }),
                            );
                        }
                    }
                    PdfMarkKind::Area { rect_pdf } => {
                        let r = meta.pdf_rect_to_page_pt(*rect_pdf);
                        let x = r[0] * scale;
                        let y = r[1] * scale;
                        let w = ((r[2] - r[0]) * scale).max(8.0);
                        let h = ((r[3] - r[1]) * scale).max(8.0);
                        let area_fill = mark.color.alpha(if mark.focused { 0.16 } else { 0.08 });
                        page_box = page_box.child(
                            el()
                                .key(mkey.clone())
                                .pin(Some(x), Some(y), None, None)
                                .w(w)
                                .h(h)
                                .fill(area_fill)
                                .border(if mark.focused { 2.5 } else { 2.0 }, mark.color)
                                .radius(3.0),
                        );
                        if mark.has_comment {
                            let px = (x + w - 5.0).clamp(0.0, disp_w - 10.0);
                            let py = (y - 5.0).clamp(0.0, disp_h - 10.0);
                            let mid = mark.id.clone();
                            let act = on_action.clone();
                            page_box = page_box.child(
                                el()
                                    .key(format!("{mkey}-pip"))
                                    .pin(Some(px), Some(py), None, None)
                                    .w(11.0)
                                    .h(11.0)
                                    .radius(6.0)
                                    .fill(mark.color)
                                    .border(1.5, Color::WHITE)
                                    .cursor(Cursor::Pointer)
                                    .help(mark.tooltip.clone())
                                    .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                                        act(s, PdfAction::MarkPressed { id: mid.clone(), page: page_num }, tx);
                                    }),
                            );
                        }
                    }
                }
            }

            // 3. Live text selection quads + floating native Rune selection bar!
            if let Some(sel) = &active_sel
                && sel.page == page_num
            {
                let sel_fill = k.c.bg_accent.alpha(0.28);
                for (ri, r) in sel.geom.rects_pt.iter().enumerate() {
                    let x = r[0] * scale;
                    let y = r[1] * scale;
                    let w = ((r[2] - r[0]) * scale).max(2.0);
                    let h = ((r[3] - r[1]) * scale).max(2.0);
                    page_box = page_box.child(
                        el()
                            .key(if ri == 0 {
                                format!("{viewer_id}-sel-anchor")
                            } else {
                                format!("{viewer_id}-sel-{ri}")
                            })
                            .pin(Some(x), Some(y), None, None)
                            .w(w)
                            .h(h)
                            .fill(sel_fill)
                            .radius(2.0),
                    );
                }

                // Floating selection bar (`[yellow][red][green][blue] Comment Copy`) directly above selection!
                if !sel.dragging && !sel.geom.quote.is_empty() && !sel.geom.rects_pt.is_empty() {
                    let first = sel.geom.rects_pt[0];
                    let last = sel.geom.rects_pt[sel.geom.rects_pt.len() - 1];
                    let bar_w = 248.0_f32;
                    let bar_h = 34.0_f32;
                    let bar_x = ((first[0] + first[2]) * 0.5 * scale - bar_w * 0.5)
                        .clamp(6.0, (disp_w - bar_w - 6.0).max(6.0));
                    let above_y = first[1] * scale - bar_h - 6.0;
                    let bar_y = if above_y >= 6.0 {
                        above_y
                    } else {
                        (last[3] * scale + 6.0).min((disp_h - bar_h - 6.0).max(6.0))
                    };
                    let mut sbar = row()
                        .key(format!("{viewer_id}-selbar"))
                        .pin(Some(bar_x), Some(bar_y), None, None)
                        .gap(5.0)
                        .center_y()
                        .px(8.0)
                        .py(5.0)
                        .radius(k.radius.md)
                        .fill(k.c.surface_raised)
                        .border(1.0, k.c.border_base);

                    for preset in PdfColorPreset::ALL {
                        let g = sel.geom.clone();
                        let act = on_action.clone();
                        sbar = sbar.child(
                            el()
                                .key(format!("{viewer_id}-sel-c-{}", preset.as_str()))
                                .w(16.0)
                                .h(16.0)
                                .radius(8.0)
                                .fill(preset.color())
                                .border(1.0, Color::BLACK.alpha(0.25))
                                .cursor(Cursor::Pointer)
                                .help(format!("Highlight {}", preset.as_str()))
                                .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                                    state(s).clear_selection();
                                    act(
                                        s,
                                        PdfAction::Highlight(PdfTextPick {
                                            page: g.page,
                                            quote: g.quote.clone(),
                                            before: g.before.clone(),
                                            after: g.after.clone(),
                                            rects_pdf: g.rects_pdf.clone(),
                                            rects_pt: g.rects_pt.clone(),
                                            color: preset,
                                        }),
                                        tx,
                                    );
                                }),
                        );
                    }
                    let g_comment = sel.geom.clone();
                    let act_c = on_action.clone();
                    sbar = sbar.child(
                        Button::new("Comment")
                            .variant(ButtonVariant::Ghost)
                            .control_size(ControlSize::Small)
                            .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                                state(s).clear_selection();
                                act_c(
                                    s,
                                    PdfAction::CommentSelection(PdfTextPick {
                                        page: g_comment.page,
                                        quote: g_comment.quote.clone(),
                                        before: g_comment.before.clone(),
                                        after: g_comment.after.clone(),
                                        rects_pdf: g_comment.rects_pdf.clone(),
                                        rects_pt: g_comment.rects_pt.clone(),
                                        color: PdfColorPreset::Yellow,
                                    }),
                                    tx,
                                );
                            })
                            .build(k)
                            .key(format!("{viewer_id}-sel-comment")),
                    );
                    let quote_copy = sel.geom.quote.clone();
                    sbar = sbar.child(
                        Button::new("Copy")
                            .variant(ButtonVariant::Ghost)
                            .control_size(ControlSize::Small)
                            .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                                tx.copy(quote_copy.clone());
                                state(s).clear_selection();
                            })
                            .build(k)
                            .key(format!("{viewer_id}-sel-copy")),
                    );
                    page_box = page_box.child(k.elevate(sbar, &k.elevation.floating));
                }
            }

            // 4. Live area-drag rubberband preview.
            if let Some(ad) = &active_area
                && ad.page == page_num
            {
                let x = ad.start_pt[0].min(ad.cur_pt[0]) * scale;
                let y = ad.start_pt[1].min(ad.cur_pt[1]) * scale;
                let w = ((ad.start_pt[0] - ad.cur_pt[0]).abs() * scale).max(2.0);
                let h = ((ad.start_pt[1] - ad.cur_pt[1]).abs() * scale).max(2.0);
                let band_fill = k.c.bg_accent.alpha(0.14);
                page_box = page_box.child(
                    el()
                        .key(format!("{viewer_id}-area-band"))
                        .pin(Some(x), Some(y), None, None)
                        .w(w)
                        .h(h)
                        .fill(band_fill)
                        .border(1.5, k.c.bg_accent)
                        .radius(2.0),
                );
            }

            // 5. Pointer drag handler on the page: text selection (char/word/line), Alt+drag / Area box,
            //    click-on-highlight, and click-on-link!
            let doc_d = doc.clone();
            let meta_d = meta.clone();
            let marks_on_page: Vec<(String, Vec<[f32; 4]>)> = marks
                .iter()
                .filter(|m| m.page == page_num)
                .map(|m| {
                    let rects = match &m.kind {
                        PdfMarkKind::Text { rects_pdf } => rects_pdf.iter().map(|&r| meta.pdf_rect_to_page_pt(r)).collect(),
                        PdfMarkKind::Area { rect_pdf } => vec![meta.pdf_rect_to_page_pt(*rect_pdf)],
                    };
                    (m.id.clone(), rects)
                })
                .collect();
            let act_d = on_action.clone();
            let vid_d = vid.clone();
            let drag_mode: Rc<RefCell<DragMode>> = Rc::new(RefCell::new(DragMode::None));
            page_box = page_box.on_drag(move |s: &mut S, d: &mut Drag, tx: &mut Tx| {
                let st = state(s);
                let x_pt = (d.x / scale).clamp(0.0, meta_d.width_pt);
                let y_pt = (d.y / scale).clamp(0.0, meta_d.height_pt);
                match d.phase {
                    Phase::Down => {
                        let is_area = st.area_mode || tx.mods().alt;
                        if is_area {
                            *drag_mode.borrow_mut() = DragMode::Area;
                            st.selection = None;
                            st.area_drag = Some(ActiveAreaDrag {
                                page: page_num,
                                start_pt: [x_pt, y_pt],
                                cur_pt: [x_pt, y_pt],
                            });
                            return;
                        }
                        let pt = doc_d.page_text(idx);
                        if let Some(hit) = pt.hit_test(x_pt, y_pt) {
                            let (a, b, mode) = match d.clicks {
                                2 => {
                                    let (lo, hi) = pt.word_bounds(hit);
                                    (lo, hi, DragMode::Word(lo, hi))
                                }
                                c if c >= 3 => {
                                    let (lo, hi) = pt.line_bounds(hit);
                                    (lo, hi, DragMode::Line(lo, hi))
                                }
                                _ => (hit, hit, DragMode::Char(hit)),
                            };
                            *drag_mode.borrow_mut() = mode;
                            if let Some(geom) = pt.selection(&meta_d, a, b) {
                                st.selection = Some(ActiveSelection {
                                    page: page_num,
                                    anchor: a,
                                    head: b,
                                    dragging: true,
                                    geom,
                                });
                            }
                        } else {
                            *drag_mode.borrow_mut() = DragMode::None;
                            st.selection = None;
                        }
                    }
                    Phase::Move => {
                        let mode = *drag_mode.borrow();
                        match mode {
                            DragMode::Area => {
                                if let Some(ad) = &mut st.area_drag {
                                    ad.cur_pt = [x_pt, y_pt];
                                }
                            }
                            DragMode::Char(anchor) => {
                                if d.dx.abs() + d.dy.abs() < 2.5 {
                                    return;
                                }
                                let pt = doc_d.page_text(idx);
                                if let Some(hit) = pt.hit_test(x_pt, y_pt)
                                    && let Some(geom) = pt.selection(&meta_d, anchor, hit)
                                {
                                    st.selection = Some(ActiveSelection {
                                        page: page_num,
                                        anchor,
                                        head: hit,
                                        dragging: true,
                                        geom,
                                    });
                                }
                            }
                            DragMode::Word(w_lo, w_hi) => {
                                let pt = doc_d.page_text(idx);
                                if let Some(hit) = pt.hit_test(x_pt, y_pt) {
                                    let (lo, hi) = pt.word_bounds(hit);
                                    let a = w_lo.min(lo);
                                    let b = w_hi.max(hi);
                                    if let Some(geom) = pt.selection(&meta_d, a, b) {
                                        st.selection = Some(ActiveSelection {
                                            page: page_num,
                                            anchor: a,
                                            head: b,
                                            dragging: true,
                                            geom,
                                        });
                                    }
                                }
                            }
                            DragMode::Line(l_lo, l_hi) => {
                                let pt = doc_d.page_text(idx);
                                if let Some(hit) = pt.hit_test(x_pt, y_pt) {
                                    let (lo, hi) = pt.line_bounds(hit);
                                    let a = l_lo.min(lo);
                                    let b = l_hi.max(hi);
                                    if let Some(geom) = pt.selection(&meta_d, a, b) {
                                        st.selection = Some(ActiveSelection {
                                            page: page_num,
                                            anchor: a,
                                            head: b,
                                            dragging: true,
                                            geom,
                                        });
                                    }
                                }
                            }
                            DragMode::None => {}
                        }
                    }
                    Phase::Up => {
                        let mode = *drag_mode.borrow();
                        *drag_mode.borrow_mut() = DragMode::None;
                        if d.cancelled() {
                            st.area_drag = None;
                            if let Some(sel) = &mut st.selection {
                                sel.dragging = false;
                            }
                            return;
                        }
                        if matches!(mode, DragMode::Area) {
                            let Some(ad) = st.area_drag.take() else { return };
                            st.area_mode = false;
                            let x0 = ad.start_pt[0].min(ad.cur_pt[0]);
                            let y0 = ad.start_pt[1].min(ad.cur_pt[1]);
                            let x1 = ad.start_pt[0].max(ad.cur_pt[0]);
                            let y1 = ad.start_pt[1].max(ad.cur_pt[1]);
                            if (x1 - x0) * scale < 8.0 || (y1 - y0) * scale < 8.0 {
                                return;
                            }
                            let area_pt = [x0, y0, x1, y1];
                            let area_pdf = meta_d.page_pt_rect_to_pdf(area_pt);
                            let quote = doc_d.page_text(idx).text_in_area(area_pt);
                            act_d(
                                s,
                                PdfAction::AreaSelected(PdfAreaPick {
                                    page: page_num,
                                    quote,
                                    area_pdf,
                                    area_pt,
                                }),
                                tx,
                            );
                            return;
                        }
                        let moved = d.dx.abs() + d.dy.abs() > 4.0;
                        if !moved && d.clicks <= 1 {
                            // Single click: check saved marks first, then PDF links, else clear selection.
                            st.selection = None;
                            for (mid, rects) in &marks_on_page {
                                if rects.iter().any(|r| {
                                    x_pt >= r[0] - 2.0 && x_pt <= r[2] + 2.0 && y_pt >= r[1] - 2.0 && y_pt <= r[3] + 2.0
                                }) {
                                    let id = mid.clone();
                                    act_d(s, PdfAction::MarkPressed { id, page: page_num }, tx);
                                    return;
                                }
                            }
                            for link in &meta_d.links {
                                let r = link.rect_pt;
                                if x_pt >= r[0] && x_pt <= r[2] && y_pt >= r[1] && y_pt <= r[3] {
                                    match &link.target {
                                        PdfLinkTarget::Page(target_page) => {
                                            st.current_page = *target_page;
                                            tx.scroll_into_view_in(
                                                PdfViewState::viewport_key(&vid_d),
                                                PdfViewState::page_key(&vid_d, *target_page),
                                            );
                                        }
                                        PdfLinkTarget::Uri(u) => {
                                            let uri = u.clone();
                                            act_d(s, PdfAction::LinkUri(uri), tx);
                                        }
                                    }
                                    return;
                                }
                            }
                            return;
                        }
                        if let Some(sel) = &mut st.selection {
                            sel.dragging = false;
                            if sel.geom.quote.trim().is_empty() {
                                st.selection = None;
                            }
                        }
                    }
                }
            });
        }

        stack = stack.child(page_box);
    }

    // Scrollable viewport around the page stack.
    let vid_layout = vid.clone();
    let scroll_for_cb = scroll_shared.clone();
    let doc_for_scroll = doc.clone();
    let cache_for_scroll = cache_shared.clone();
    let vis_for_scroll = vis_page_shared.clone();
    let label_for_scroll = page_label_shared.clone();
    let mut viewport = col()
        .key(vp_key.clone())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0)
        .fill(k.c.bg_base)
        .scroll_xy()
        .on_scroll_offset(move |pos: ScrollPos| {
            let vw = if pos.viewport[0] > 1.0 { pos.viewport[0] } else { 820.0 };
            let vh = if pos.viewport[1] > 1.0 { pos.viewport[1] } else { 700.0 };
            if let Ok(mut tr) = scroll_for_cb.lock() {
                tr.y = pos.offset[1];
                if pos.viewport[0] > 1.0 {
                    tr.viewport_w = pos.viewport[0];
                }
                if pos.viewport[1] > 1.0 {
                    tr.viewport_h = pos.viewport[1];
                }
            }
            // Compute newly visible pages & schedule background hayro rasterization directly (zero view rebuilds!).
            let top = pos.offset[1].max(0.0);
            let bot = top + vh;
            let mid = top + vh * 0.35;
            let avail_w = (vw - STACK_PAD * 2.0 - 20.0).max(200.0);
            let mut y = STACK_PAD;
            let mut first_v: Option<usize> = None;
            let mut last_v = 0usize;
            let mut mid_p = 0usize;
            for (p_idx, meta) in doc_for_scroll.pages().iter().enumerate() {
                let sc = match zoom_mode {
                    ZoomMode::Custom(s) => s.clamp(MIN_ZOOM, MAX_ZOOM),
                    ZoomMode::FitWidth => (avail_w / meta.width_pt.max(1.0)).clamp(MIN_ZOOM, MAX_ZOOM),
                };
                let y1 = y + meta.height_pt * sc;
                if y1 >= top && y <= bot {
                    if first_v.is_none() {
                        first_v = Some(p_idx);
                    }
                    last_v = p_idx;
                }
                if mid >= y && mid <= y1 + PAGE_GAP {
                    mid_p = p_idx;
                }
                y = y1 + PAGE_GAP;
            }
            let n = doc_for_scroll.page_count();
            let lo = first_v.unwrap_or(0).saturating_sub(1);
            let hi = (last_v + 2).min(n.saturating_sub(1));
            if let Ok(mut c) = cache_for_scroll.lock() {
                for p_idx in lo..=hi {
                    if let Some(meta) = doc_for_scroll.page_meta(p_idx) {
                        let sc = match zoom_mode {
                            ZoomMode::Custom(s) => s.clamp(MIN_ZOOM, MAX_ZOOM),
                            ZoomMode::FitWidth => (avail_w / meta.width_pt.max(1.0)).clamp(MIN_ZOOM, MAX_ZOOM),
                        };
                        let _ = c.page_pixels(&doc_for_scroll, p_idx, sc * hidpi);
                    }
                }
            }
            let new_page = (mid_p + 1).clamp(1, n.max(1));
            vis_for_scroll.store(new_page, std::sync::atomic::Ordering::Relaxed);
            label_for_scroll.set(format!("p. {new_page} / {n}"));
        })
        .on_layout_tx(move |s: &mut S, r, tx| {
            let st = state(s);
            st.viewport_rect = r;
            let sc = tx.scale();
            if sc.is_finite() && sc >= 1.0 {
                st.hidpi = sc;
            }
            if let Ok(mut tr) = st.scroll.lock() {
                if r[2] > 1.0 {
                    tr.viewport_w = r[2];
                }
                if r[3] > 1.0 {
                    tr.viewport_h = r[3];
                }
            }
            st.flush_scroll(&vid_layout, tx);
        })
        .on_wheel(move |s: &mut S, ev: WheelEvent, _tx: &mut Tx| {
            if !(ev.mods.ctrl || ev.mods.cmd) {
                return false;
            }
            let st = state(s);
            if ev.dy < 0.0 {
                st.zoom_in();
            } else if ev.dy > 0.0 {
                st.zoom_out();
            }
            true
        })
        .child(stack);

    // Ensure vertical scroll spec is attached cleanly (scroll_xy enables both axes).
    let _ = ScrollSpec::default();

    // Bottom toolbar: zoom, page indicator/jump, Area mode, Find!
    let mut tools = row()
        .key(format!("{viewer_id}-tools"))
        .w_full()
        .h(TOOLS_H)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .fill(k.c.layer_01)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_weak);

    tools = tools
        .child(
            Button::new("−")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .help("Zoom out (Ctrl+-)")
                .on_press(move |s: &mut S| state(s).zoom_out())
                .build(k)
                .key(format!("{viewer_id}-zoom-out")),
        )
        .child(
            Button::new(format!("{zoom_pct}%"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .help("Toggle Fit-Width / 100% (Ctrl+0)")
                .on_press(move |s: &mut S| state(s).toggle_fit_width())
                .build(k)
                .key(format!("{viewer_id}-zoom-pct")),
        )
        .child(
            Button::new("+")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .help("Zoom in (Ctrl++)")
                .on_press(move |s: &mut S| state(s).zoom_in())
                .build(k)
                .key(format!("{viewer_id}-zoom-in")),
        );

    if goto_open {
        let goto_key = format!("{viewer_id}-goto-input");
        let vid_g = vid.clone();
        tools = tools.child(
            el().w(68.0).child(
                TextInput::new(&goto_edit_snap)
                    .placeholder("Page")
                    .on_edit(move |s: &mut S| &mut state(s).goto_edit)
                    .on_submit(move |s: &mut S, tx| {
                        let st = state(s);
                        if let Ok(p) = st.goto_edit.text.trim().parse::<usize>() {
                            st.request_page(p);
                            st.flush_scroll(&vid_g, tx);
                        }
                        st.goto_open = false;
                    })
                    .on_key(move |s: &mut S, ev: &KeyEvent, _| {
                        if ev.key == Key::Escape {
                            state(s).goto_open = false;
                            return true;
                        }
                        false
                    })
                    .build(k)
                    .key(goto_key),
            ),
        );
    } else {
        let goto_focus = format!("{viewer_id}-goto-input");
        tools = tools.child(
            el()
                .key(format!("{viewer_id}-page-btn"))
                .px(8.0)
                .py(4.0)
                .radius(k.radius.sm)
                .cursor(Cursor::Pointer)
                .help("Click to jump to a page")
                .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                    let st = state(s);
                    let cur = st.active_page();
                    st.goto_edit = TextEdit::new(&cur.to_string());
                    st.goto_open = true;
                    tx.focus(goto_focus.clone(), true);
                })
                .child(
                    text(format!("p. {cur_page} / {total_pages}"))
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .live_text(&page_label_shared),
                ),
        );
    }

    tools = tools.child(
        Button::new("▢ Area")
            .variant(if area_mode { ButtonVariant::Submit } else { ButtonVariant::Ghost })
            .control_size(ControlSize::Small)
            .help("Drag a rectangle on a page to comment on a figure or region (or hold Alt and drag)")
            .on_press(move |s: &mut S| {
                let st = state(s);
                st.area_mode = !st.area_mode;
            })
            .build(k)
            .key(format!("{viewer_id}-area-btn")),
    );

    tools = tools.child(el().grow(1.0));

    if find_open {
        let find_key = format!("{viewer_id}-find-input");
        let vid_f = vid.clone();
        let vid_f2 = vid.clone();
        let vid_f3 = vid.clone();
        let hit_label = if find_hits.is_empty() {
            if find_edit_snap.text.trim().is_empty() {
                String::new()
            } else {
                "0 / 0".into()
            }
        } else {
            format!("{} / {}", find_idx + 1, find_hits.len())
        };
        tools = tools
            .child(
                el().w(180.0).child(
                    TextInput::new(&find_edit_snap)
                        .placeholder("Find in PDF…")
                        .on_edit(move |s: &mut S| &mut state(s).find_edit)
                        .on_change(move |s: &mut S, tx| {
                            let st = state(s);
                            st.run_search();
                            st.flush_scroll(&vid_f, tx);
                        })
                        .on_submit(move |s: &mut S, tx| {
                            state(s).step_search(false, &vid_f2, tx);
                        })
                        .on_key(move |s: &mut S, ev: &KeyEvent, tx| {
                            if ev.key == Key::Escape {
                                let st = state(s);
                                st.find_open = false;
                                st.find_hits.clear();
                                st.find_query.clear();
                                st.find_edit = TextEdit::default();
                                return true;
                            }
                            if ev.key == Key::Enter && ev.mods.shift {
                                state(s).step_search(true, &vid_f3, tx);
                                return true;
                            }
                            false
                        })
                        .build(k)
                        .key(find_key),
                ),
            )
            .child(text(hit_label).font(k.ty.small).color(k.c.text_muted));
    } else {
        let find_focus = format!("{viewer_id}-find-input");
        tools = tools.child(
            Button::new("Find")
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .help("Find in PDF (Ctrl+F)")
                .on_press_tx(move |s: &mut S, tx: &mut Tx| {
                    state(s).find_open = true;
                    tx.focus(find_focus.clone(), true);
                })
                .build(k)
                .key(format!("{viewer_id}-find-btn")),
        );
    }

    // Keyboard shortcuts on the viewer root (Ctrl+C copy selection, Ctrl+F find, Ctrl++/-/0 zoom, Esc clear).
    let find_focus_key = format!("{viewer_id}-find-input");
    viewport = viewport.focusable(true).on_key(move |s: &mut S, ev: &KeyEvent, tx: &mut Tx| {
        let st = state(s);
        let mod_on = ev.mods.ctrl || ev.mods.cmd;
        match &ev.key {
            Key::Command('c') | Key::Text(_) if mod_on && is_char(ev, 'c') => {
                if let Some(sel) = &st.selection
                    && !sel.geom.quote.is_empty()
                {
                    tx.copy(sel.geom.quote.clone());
                    return true;
                }
                false
            }
            Key::Command('f') | Key::Text(_) if mod_on && is_char(ev, 'f') => {
                st.find_open = true;
                tx.focus(find_focus_key.clone(), true);
                true
            }
            Key::Command('=') | Key::Command('+') | Key::Text(_) if mod_on && (is_char(ev, '=') || is_char(ev, '+')) => {
                st.zoom_in();
                true
            }
            Key::Command('-') | Key::Text(_) if mod_on && is_char(ev, '-') => {
                st.zoom_out();
                true
            }
            Key::Command('0') | Key::Text(_) if mod_on && is_char(ev, '0') => {
                st.zoom = ZoomMode::FitWidth;
                true
            }
            Key::Escape if ev.mods == Mods::default() => {
                if st.selection.is_some() || st.area_mode || st.find_open {
                    st.clear_selection();
                    st.area_mode = false;
                    if st.find_open {
                        st.find_open = false;
                        st.find_hits.clear();
                        st.find_query.clear();
                    }
                    return true;
                }
                false
            }
            _ => false,
        }
    });

    col()
        .key(format!("{viewer_id}-root"))
        .w_full()
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .child(viewport)
        .child(tools)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragMode {
    None,
    Area,
    Char(usize),
    Word(usize, usize),
    Line(usize, usize),
}

fn is_char(ev: &KeyEvent, target: char) -> bool {
    match &ev.key {
        Key::Command(c) => c.eq_ignore_ascii_case(&target),
        Key::Text(s) => s.len() == 1 && s.chars().next().is_some_and(|c| c.eq_ignore_ascii_case(&target)),
        _ => false,
    }
}
