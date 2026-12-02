//! Pure-Rust PDF document model: page geometry, PDF↔display coordinate transforms,
//! glyph-level text extraction with bounding boxes, hit-testing, word/line/range selection,
//! full-document search, and `/Annots` link extraction via `hayro`.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, font::{Glyph, GlyphRun}, interpret_page,
};
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::object::dict::keys;
use hayro::hayro_syntax::object::{Array, Dict, Name, Object, ObjectIdentifier, String as PdfString};
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::{Affine, BezPath, Point, Rect, Shape};

/// Target of a clickable PDF `/Link` annotation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdfLinkTarget {
    /// Internal jump to a 1-based page number.
    Page(usize),
    /// External URI (`/A` `/S /URI`). Never opened automatically; surfaced to the app callback.
    Uri(String),
}

/// A link annotation extracted from a page's `/Annots` array.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfLink {
    /// Bounding box in top-left page display points `[left, top, right, bottom]`.
    pub rect_pt: [f32; 4],
    /// Destination target.
    pub target: PdfLinkTarget,
}

/// Immutable geometry & link metadata for a single PDF page.
#[derive(Clone, Debug)]
pub struct PageMeta {
    /// 1-based page number.
    pub number: usize,
    /// Displayed page width in points (after `/CropBox` and `/Rotate`).
    pub width_pt: f32,
    /// Displayed page height in points (after `/CropBox` and `/Rotate`).
    pub height_pt: f32,
    /// Affine transform from PDF bottom-left user space to top-left display point space.
    pub pdf_to_page: [f64; 6],
    /// Inverse affine transform from top-left display point space to PDF bottom-left user space.
    pub page_to_pdf: [f64; 6],
    /// Link annotations on this page.
    pub links: Vec<PdfLink>,
}

impl PageMeta {
    /// Convert a PDF user-space rectangle `[x1, y1, x2, y2]` into top-left display points `[left, top, right, bottom]`.
    pub fn pdf_rect_to_page_pt(&self, r: [f32; 4]) -> [f32; 4] {
        let aff = Affine::new(self.pdf_to_page);
        let rect = Rect::new(
            f64::from(r[0].min(r[2])),
            f64::from(r[1].min(r[3])),
            f64::from(r[0].max(r[2])),
            f64::from(r[1].max(r[3])),
        );
        let mapped = aff.transform_rect_bbox(rect);
        [
            (mapped.x0 as f32).clamp(0.0, self.width_pt),
            (mapped.y0 as f32).clamp(0.0, self.height_pt),
            (mapped.x1 as f32).clamp(0.0, self.width_pt),
            (mapped.y1 as f32).clamp(0.0, self.height_pt),
        ]
    }

    /// Convert a top-left display-point rectangle `[left, top, right, bottom]` into PDF user space `[x1, y1, x2, y2]`.
    pub fn page_pt_rect_to_pdf(&self, r: [f32; 4]) -> [f32; 4] {
        let aff = Affine::new(self.page_to_pdf);
        let rect = Rect::new(
            f64::from(r[0].min(r[2])),
            f64::from(r[1].min(r[3])),
            f64::from(r[0].max(r[2])),
            f64::from(r[1].max(r[3])),
        );
        let mapped = aff.transform_rect_bbox(rect);
        [
            round1(mapped.x0 as f32),
            round1(mapped.y0 as f32),
            round1(mapped.x1 as f32),
            round1(mapped.y1 as f32),
        ]
    }
}

fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

/// One extracted character (or ligature) with its visual bounding box on the page.
#[derive(Clone, Debug)]
pub struct GlyphBox {
    /// Unicode text emitted by this glyph (usually 1 char, occasionally a ligature like `"fi"`).
    pub text: String,
    /// Byte offset start in [`PageText::plain_text`].
    pub byte_start: usize,
    /// Byte offset end in [`PageText::plain_text`].
    pub byte_end: usize,
    /// Visual bounding box in top-left display points `[left, top, right, bottom]`.
    pub rect_pt: [f32; 4],
    /// Visual line index within the page.
    pub line: usize,
}

/// Resolved text selection geometry & surrounding context for a page range.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionGeometry {
    /// 1-based page number.
    pub page: usize,
    /// Selected text (whitespace-normalized across line breaks).
    pub quote: String,
    /// Up to 48 characters immediately preceding the selection (for re-anchoring after PDF edits).
    pub before: String,
    /// Up to 48 characters immediately following the selection.
    pub after: String,
    /// Merged per-line rectangles in top-left display points `[left, top, right, bottom]`.
    pub rects_pt: Vec<[f32; 4]>,
    /// Merged per-line rectangles in PDF bottom-left user space `[x1, y1, x2, y2]` (Zotero compatible).
    pub rects_pdf: Vec<[f32; 4]>,
}

/// A single full-document search match.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    /// 1-based page number.
    pub page: usize,
    /// Start glyph index (inclusive) in [`PageText::glyphs`].
    pub start_glyph: usize,
    /// End glyph index (inclusive) in [`PageText::glyphs`].
    pub end_glyph: usize,
    /// Merged per-line rectangles in top-left display points `[left, top, right, bottom]`.
    pub rects_pt: Vec<[f32; 4]>,
}

/// Extracted text layout for a single PDF page (computed lazily and cached).
#[derive(Clone, Debug, Default)]
pub struct PageText {
    /// Glyphs in reading order (grouped into visual lines).
    pub glyphs: Vec<GlyphBox>,
    /// Full page text with inferred spaces and newlines.
    pub plain_text: String,
}

impl PageText {
    /// Hit-test a display-point position `(x_pt, y_pt)` to the nearest glyph index.
    pub fn hit_test(&self, x_pt: f32, y_pt: f32) -> Option<usize> {
        if self.glyphs.is_empty() {
            return None;
        }
        // First pass: find the closest visual line vertically (prefer lines whose vertical span contains y_pt).
        let mut best_line_dist = f32::INFINITY;
        let mut best_line = 0usize;
        let mut i = 0;
        while i < self.glyphs.len() {
            let line = self.glyphs[i].line;
            let mut min_y = self.glyphs[i].rect_pt[1];
            let mut max_y = self.glyphs[i].rect_pt[3];
            let mut j = i + 1;
            while j < self.glyphs.len() && self.glyphs[j].line == line {
                min_y = min_y.min(self.glyphs[j].rect_pt[1]);
                max_y = max_y.max(self.glyphs[j].rect_pt[3]);
                j += 1;
            }
            let dy = if y_pt < min_y {
                min_y - y_pt
            } else if y_pt > max_y {
                y_pt - max_y
            } else {
                0.0
            };
            // If two lines overlap vertically (e.g. multi-column layout!), prefer the one closest in X too.
            let line_min_x = self.glyphs[i..j].iter().map(|g| g.rect_pt[0]).fold(f32::INFINITY, f32::min);
            let line_max_x = self.glyphs[i..j].iter().map(|g| g.rect_pt[2]).fold(f32::NEG_INFINITY, f32::max);
            let dx = if x_pt < line_min_x {
                line_min_x - x_pt
            } else if x_pt > line_max_x {
                x_pt - line_max_x
            } else {
                0.0
            };
            let score = dy * 4.0 + dx * 0.25;
            if score < best_line_dist {
                best_line_dist = score;
                best_line = line;
            }
            i = j;
        }
        // Second pass: pick the glyph on `best_line` closest horizontally to `x_pt`.
        let mut best_idx = None;
        let mut best_dx = f32::INFINITY;
        for (idx, g) in self.glyphs.iter().enumerate() {
            if g.line != best_line {
                continue;
            }
            let cx = 0.5 * (g.rect_pt[0] + g.rect_pt[2]);
            let dx = (x_pt - cx).abs();
            if dx < best_dx {
                best_dx = dx;
                best_idx = Some(idx);
            }
        }
        best_idx
    }

    /// Expand a glyph index to the surrounding word `(start_idx, end_idx)` (inclusive) for double-click selection.
    pub fn word_bounds(&self, idx: usize) -> (usize, usize) {
        if self.glyphs.is_empty() {
            return (0, 0);
        }
        let idx = idx.min(self.glyphs.len() - 1);
        let is_word = |g: &GlyphBox| g.text.chars().any(|c| c.is_alphanumeric() || c == '_' || c == '-');
        if !is_word(&self.glyphs[idx]) {
            return (idx, idx);
        }
        let line = self.glyphs[idx].line;
        let mut lo = idx;
        while lo > 0 && self.glyphs[lo - 1].line == line && is_word(&self.glyphs[lo - 1]) {
            // Stop at synthetic word-gap spaces in plain_text.
            let prev_end = self.glyphs[lo - 1].byte_end;
            let cur_start = self.glyphs[lo].byte_start;
            if cur_start > prev_end && self.plain_text[prev_end..cur_start].contains(char::is_whitespace) {
                break;
            }
            lo -= 1;
        }
        let mut hi = idx;
        while hi + 1 < self.glyphs.len() && self.glyphs[hi + 1].line == line && is_word(&self.glyphs[hi + 1]) {
            let cur_end = self.glyphs[hi].byte_end;
            let next_start = self.glyphs[hi + 1].byte_start;
            if next_start > cur_end && self.plain_text[cur_end..next_start].contains(char::is_whitespace) {
                break;
            }
            hi += 1;
        }
        (lo, hi)
    }

    /// Expand a glyph index to its entire visual line `(start_idx, end_idx)` (inclusive) for triple-click selection.
    pub fn line_bounds(&self, idx: usize) -> (usize, usize) {
        if self.glyphs.is_empty() {
            return (0, 0);
        }
        let idx = idx.min(self.glyphs.len() - 1);
        let line = self.glyphs[idx].line;
        let mut lo = idx;
        while lo > 0 && self.glyphs[lo - 1].line == line {
            lo -= 1;
        }
        let mut hi = idx;
        while hi + 1 < self.glyphs.len() && self.glyphs[hi + 1].line == line {
            hi += 1;
        }
        (lo, hi)
    }

    /// Compute merged line rects, normalized quote, and 48-char before/after context for glyph range `[a..=b]`.
    pub fn selection(&self, meta: &PageMeta, a: usize, b: usize) -> Option<SelectionGeometry> {
        if self.glyphs.is_empty() {
            return None;
        }
        let lo = a.min(b).min(self.glyphs.len() - 1);
        let hi = a.max(b).min(self.glyphs.len() - 1);
        let byte_lo = self.glyphs[lo].byte_start;
        let byte_hi = self.glyphs[hi].byte_end;
        let raw_slice = self.plain_text.get(byte_lo..byte_hi).unwrap_or("");
        let quote = normalize_ws(raw_slice);
        let before = tail_chars(self.plain_text.get(..byte_lo).unwrap_or(""), 48);
        let after = head_chars(self.plain_text.get(byte_hi..).unwrap_or(""), 48);
        let rects_pt = merge_glyph_rects(&self.glyphs[lo..=hi]);
        let rects_pdf = rects_pt.iter().map(|&r| meta.page_pt_rect_to_pdf(r)).collect();
        Some(SelectionGeometry {
            page: meta.number,
            quote,
            before,
            after,
            rects_pt,
            rects_pdf,
        })
    }

    /// Extract all text whose glyph centers fall inside `area_pt` (`[left, top, right, bottom]`).
    pub fn text_in_area(&self, area_pt: [f32; 4]) -> String {
        let x0 = area_pt[0].min(area_pt[2]);
        let y0 = area_pt[1].min(area_pt[3]);
        let x1 = area_pt[0].max(area_pt[2]);
        let y1 = area_pt[1].max(area_pt[3]);
        let mut out = String::new();
        let mut prev_line: Option<usize> = None;
        let mut prev_end: Option<usize> = None;
        for g in &self.glyphs {
            let cx = 0.5 * (g.rect_pt[0] + g.rect_pt[2]);
            let cy = 0.5 * (g.rect_pt[1] + g.rect_pt[3]);
            if cx >= x0 && cx <= x1 && cy >= y0 && cy <= y1 {
                if let Some(pl) = prev_line {
                    if pl != g.line {
                        out.push(' ');
                    } else if let Some(pe) = prev_end
                        && g.byte_start > pe
                        && self.plain_text.get(pe..g.byte_start).is_some_and(|s| s.contains(char::is_whitespace))
                    {
                        out.push(' ');
                    }
                }
                out.push_str(&g.text);
                prev_line = Some(g.line);
                prev_end = Some(g.byte_end);
            }
        }
        normalize_ws(&out)
    }

    /// Find all case-insensitive occurrences of `query` on this page.
    pub fn search(&self, page_number: usize, query: &str) -> Vec<SearchHit> {
        let q = query.trim();
        if q.is_empty() || self.glyphs.is_empty() {
            return Vec::new();
        }
        let q_low: Vec<char> = q.to_lowercase().chars().collect();
        if q_low.is_empty() {
            return Vec::new();
        }
        // Build lowercase char stream mapped back to glyph indices (preserving inter-word spaces).
        let mut chars: Vec<char> = Vec::with_capacity(self.plain_text.len());
        let mut owner: Vec<Option<usize>> = Vec::with_capacity(self.plain_text.len());
        let mut byte_cursor = 0usize;
        for (gi, g) in self.glyphs.iter().enumerate() {
            if g.byte_start > byte_cursor {
                if let Some(gap) = self.plain_text.get(byte_cursor..g.byte_start) {
                    for c in gap.chars() {
                        chars.push(if c.is_whitespace() { ' ' } else { c.to_lowercase().next().unwrap_or(c) });
                        owner.push(None);
                    }
                }
            }
            for c in g.text.chars() {
                for lc in c.to_lowercase() {
                    chars.push(lc);
                    owner.push(Some(gi));
                }
            }
            byte_cursor = g.byte_end;
        }
        if chars.len() < q_low.len() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        let mut i = 0;
        while i + q_low.len() <= chars.len() {
            if chars[i..i + q_low.len()] == q_low[..] {
                let first_g = owner[i..i + q_low.len()].iter().flatten().copied().next();
                let last_g = owner[i..i + q_low.len()].iter().rev().flatten().copied().next();
                if let (Some(sg), Some(eg)) = (first_g, last_g) {
                    hits.push(SearchHit {
                        page: page_number,
                        start_glyph: sg,
                        end_glyph: eg,
                        rects_pt: merge_glyph_rects(&self.glyphs[sg..=eg]),
                    });
                }
                i += q_low.len();
            } else {
                i += 1;
            }
        }
        hits
    }
}

/// A parsed, thread-safe PDF document ready for background rendering and text selection.
pub struct PdfDoc {
    /// Monotonic document id (distinguishes revisions of the same path in caches).
    pub id: u64,
    bytes: Arc<Vec<u8>>,
    pdf: Pdf,
    pages: Vec<PageMeta>,
    text_cache: Vec<OnceLock<Arc<PageText>>>,
}

impl std::fmt::Debug for PdfDoc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfDoc")
            .field("id", &self.id)
            .field("pages", &self.pages.len())
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

impl PdfDoc {
    /// Parse a PDF from raw bytes.
    pub fn from_bytes(bytes: Arc<Vec<u8>>) -> Result<Self, String> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);

        let pdf = Pdf::new(bytes.clone()).map_err(|e| format!("could not parse PDF: {e:?}"))?;
        let raw_pages = pdf.pages();
        if raw_pages.is_empty() {
            return Err("PDF contains no pages".into());
        }
        // Build object-id -> 1-based page number map so internal `/Link` annotations resolve cleanly.
        let mut pages = Vec::with_capacity(raw_pages.len());
        let mut page_obj_ids: Vec<Option<ObjectIdentifier>> = Vec::with_capacity(raw_pages.len());
        for p in raw_pages.iter() {
            page_obj_ids.push(p.raw().obj_id());
        }
        for (idx, p) in raw_pages.iter().enumerate() {
            let (width_pt, height_pt) = p.render_dimensions();
            let t = p.initial_transform(true).to_kurbo();
            let pdf_to_page = t.as_coeffs();
            let inv = t.inverse().as_coeffs();
            let mut meta = PageMeta {
                number: idx + 1,
                width_pt: width_pt.max(1.0),
                height_pt: height_pt.max(1.0),
                pdf_to_page,
                page_to_pdf: inv,
                links: Vec::new(),
            };
            meta.links = extract_links(p, &meta, &page_obj_ids);
            pages.push(meta);
        }
        let text_cache = (0..pages.len()).map(|_| OnceLock::new()).collect();
        Ok(Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            bytes,
            pdf,
            pages,
            text_cache,
        })
    }

    /// Load and parse a PDF from a local file path.
    pub fn from_file(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
        Self::from_bytes(Arc::new(bytes))
    }

    /// Number of pages in the document.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Raw bytes backing the document.
    pub fn bytes(&self) -> &Arc<Vec<u8>> {
        &self.bytes
    }

    /// Access the underlying `hayro_syntax::Pdf` for rendering.
    pub(crate) fn raw_pdf(&self) -> &Pdf {
        &self.pdf
    }

    /// Metadata for all pages (0-indexed).
    pub fn pages(&self) -> &[PageMeta] {
        &self.pages
    }

    /// Metadata for a 0-based page index.
    pub fn page_meta(&self, page_idx: usize) -> Option<&PageMeta> {
        self.pages.get(page_idx)
    }

    /// Lazily extract and cache glyph-level text layout for a 0-based page index.
    pub fn page_text(&self, page_idx: usize) -> Arc<PageText> {
        let Some(slot) = self.text_cache.get(page_idx) else {
            return Arc::new(PageText::default());
        };
        slot.get_or_init(|| {
            let Some(page) = self.pdf.pages().get(page_idx) else {
                return Arc::new(PageText::default());
            };
            let meta = &self.pages[page_idx];
            Arc::new(extract_page_text(&self.pdf, page, meta))
        })
        .clone()
    }

    /// Search all pages for case-insensitive occurrences of `query`.
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let q = query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let mut all = Vec::new();
        for idx in 0..self.pages.len() {
            let text = self.page_text(idx);
            all.extend(text.search(idx + 1, q));
        }
        all
    }
}

/// Raw glyph collected during `hayro_interpret::interpret_page`.
struct RawGlyph {
    text: String,
    rect_pt: [f32; 4],
    baseline_y: f32,
    font_size: f32,
}

struct TextExtractor {
    glyphs: Vec<RawGlyph>,
    page_w: f32,
    page_h: f32,
}

impl Device<'_> for TextExtractor {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'_>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
    fn draw_image(&mut self, _: Image<'_, '_>, _: ImageDrawProps<'_>) {}

    fn draw_glyph_run(&mut self, glyph_run: &GlyphRun<'_, '_>, props: DrawProps<'_>, _: &DrawMode) {
        for glyph in glyph_run.glyphs() {
            let Some(u) = glyph.as_unicode() else { continue };
            let text = match u {
                BfString::Char(c) => {
                    if c.is_control() && c != '\t' {
                        continue;
                    }
                    c.to_string()
                }
                BfString::String(s) => {
                    if s.is_empty() || s.chars().all(|c| c.is_control() && c != '\t') {
                        continue;
                    }
                    s
                }
            };
            let full = props.transform * glyph.transform();
            let adv = match &**glyph {
                Glyph::Outline(g) => g.advance_width().unwrap_or_else(|| {
                    let bb = g.outline().bounding_box();
                    if bb.width() > 1.0 { bb.x1 as f32 } else { 520.0 }
                }),
                Glyph::Type3(g) => g.advance_width().unwrap_or(520.0),
            };
            // Glyph coordinates are in 1000-unit em space (ascent ~850, descent ~-220).
            let w_em = f64::from(adv.max(120.0));
            let p0 = full * Point::new(0.0, 0.0);
            let p_top = full * Point::new(0.0, 850.0);
            let font_size = p0.distance(p_top) as f32;
            let em_box = Rect::new(0.0, -220.0, w_em, 850.0);
            let bb = full.transform_rect_bbox(em_box);
            let x0 = (bb.x0 as f32).clamp(0.0, self.page_w);
            let y0 = (bb.y0 as f32).clamp(0.0, self.page_h);
            let x1 = (bb.x1 as f32).clamp(0.0, self.page_w);
            let y1 = (bb.y1 as f32).clamp(0.0, self.page_h);
            if x1 - x0 < 0.2 || y1 - y0 < 0.2 {
                continue;
            }
            self.glyphs.push(RawGlyph {
                text,
                rect_pt: [x0, y0, x1, y1],
                baseline_y: p0.y as f32,
                font_size: font_size.max(4.0),
            });
        }
    }
}

fn extract_page_text(pdf: &Pdf, page: &Page<'_>, meta: &PageMeta) -> PageText {
    let settings = InterpreterSettings::default();
    let cache = InterpreterCache::new();
    let initial = Affine::new(meta.pdf_to_page);
    let target = Rect::new(0.0, 0.0, f64::from(meta.width_pt), f64::from(meta.height_pt));
    let mut ctx = Context::new(initial, target, &cache, pdf.xref(), settings);
    let mut dev = TextExtractor {
        glyphs: Vec::new(),
        page_w: meta.width_pt,
        page_h: meta.height_pt,
    };
    interpret_page(page, &mut ctx, &mut dev);
    build_page_text(dev.glyphs)
}

/// Group raw glyphs into visual lines, insert synthetic spaces/newlines, and build `PageText`.
fn build_page_text(raw: Vec<RawGlyph>) -> PageText {
    if raw.is_empty() {
        return PageText::default();
    }
    // Preserve content stream order within lines, starting a new line whenever baseline jumps
    // or x moves sharply backwards (handling both single-column and multi-column PDFs cleanly).
    let mut lines: Vec<Vec<RawGlyph>> = Vec::new();
    for g in raw {
        // Ignore pure whitespace glyphs if we'll synthesize spaces cleanly; keep non-empty chars.
        if g.text.trim().is_empty() {
            continue;
        }
        let starts_new_line = match lines.last().and_then(|l| l.last()) {
            None => true,
            Some(prev) => {
                let tol = (prev.font_size.max(g.font_size) * 0.45).max(3.0);
                let dy = (g.baseline_y - prev.baseline_y).abs();
                let back_x = g.rect_pt[0] < prev.rect_pt[0] - prev.font_size * 0.5;
                dy > tol || back_x
            }
        };
        if starts_new_line {
            lines.push(vec![g]);
        } else if let Some(line) = lines.last_mut() {
            line.push(g);
        }
    }

    let mut glyphs = Vec::new();
    let mut plain_text = String::new();
    for (line_idx, line) in lines.into_iter().enumerate() {
        if line_idx > 0 && !plain_text.is_empty() {
            plain_text.push('\n');
        }
        let mut prev_right: Option<f32> = None;
        let mut prev_size: f32 = 10.0;
        for g in line {
            if let Some(pr) = prev_right {
                let gap = g.rect_pt[0] - pr;
                let space_thresh = (prev_size.min(g.font_size) * 0.18).max(1.4);
                if gap > space_thresh {
                    plain_text.push(' ');
                }
            }
            let byte_start = plain_text.len();
            plain_text.push_str(&g.text);
            let byte_end = plain_text.len();
            prev_right = Some(g.rect_pt[2]);
            prev_size = g.font_size;
            glyphs.push(GlyphBox {
                text: g.text,
                byte_start,
                byte_end,
                rect_pt: g.rect_pt,
                line: line_idx,
            });
        }
    }
    PageText { glyphs, plain_text }
}

/// Merge adjacent glyph boxes on the same visual line into crisp highlight rectangles.
fn merge_glyph_rects(slice: &[GlyphBox]) -> Vec<[f32; 4]> {
    let mut out: Vec<[f32; 4]> = Vec::new();
    let mut cur_line: Option<usize> = None;
    for g in slice {
        let r = g.rect_pt;
        if cur_line == Some(g.line)
            && let Some(last) = out.last_mut()
        {
            last[0] = last[0].min(r[0]);
            last[1] = last[1].min(r[1]);
            last[2] = last[2].max(r[2]);
            last[3] = last[3].max(r[3]);
            continue;
        }
        cur_line = Some(g.line);
        out.push(r);
    }
    out
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn tail_chars(s: &str, max_chars: usize) -> String {
    let norm = normalize_ws(s);
    let chars: Vec<char> = norm.chars().collect();
    if chars.len() <= max_chars {
        norm
    } else {
        chars[chars.len() - max_chars..].iter().collect()
    }
}

fn head_chars(s: &str, max_chars: usize) -> String {
    let norm = normalize_ws(s);
    norm.chars().take(max_chars).collect()
}

/// Extract `/Subtype /Link` annotations from a page's `/Annots` array.
fn extract_links(
    page: &Page<'_>,
    meta: &PageMeta,
    page_obj_ids: &[Option<ObjectIdentifier>],
) -> Vec<PdfLink> {
    let mut links = Vec::new();
    let Some(annots) = page.raw().get::<Array<'_>>(keys::ANNOTS) else {
        return links;
    };
    for annot in annots.iter::<Dict<'_>>() {
        let is_link = annot
            .get::<Name<'_>>(keys::SUBTYPE)
            .is_some_and(|n| n.as_ref() == b"Link");
        if !is_link {
            continue;
        }
        let Some(rect_arr) = annot.get::<Array<'_>>(keys::RECT) else {
            continue;
        };
        let nums: Vec<f32> = rect_arr.iter::<f32>().collect();
        if nums.len() != 4 {
            continue;
        }
        let rect_pt = meta.pdf_rect_to_page_pt([nums[0], nums[1], nums[2], nums[3]]);
        if rect_pt[2] - rect_pt[0] < 1.0 || rect_pt[3] - rect_pt[1] < 1.0 {
            continue;
        }
        if let Some(target) = resolve_link_target(&annot, page_obj_ids) {
            links.push(PdfLink { rect_pt, target });
        }
    }
    links
}

fn resolve_link_target(
    annot: &Dict<'_>,
    page_obj_ids: &[Option<ObjectIdentifier>],
) -> Option<PdfLinkTarget> {
    // Direct `/Dest` array: [page_ref, /XYZ, ...]
    if let Some(dest) = annot.get::<Array<'_>>(keys::DEST)
        && let Some(page_num) = dest_array_page(&dest, page_obj_ids)
    {
        return Some(PdfLinkTarget::Page(page_num));
    }
    // Action dictionary `/A`
    if let Some(action) = annot.get::<Dict<'_>>(keys::A) {
        let kind = action.get::<Name<'_>>(keys::S);
        if kind.as_ref().is_some_and(|k| k.as_ref() == b"URI")
            && let Some(uri) = action.get::<PdfString<'_>>(keys::URI)
            && let Ok(s) = std::str::from_utf8(uri.as_bytes())
        {
            return Some(PdfLinkTarget::Uri(s.to_string()));
        }
        if kind.as_ref().is_some_and(|k| k.as_ref() == b"GoTo")
            && let Some(dest) = action.get::<Array<'_>>(keys::D)
            && let Some(page_num) = dest_array_page(&dest, page_obj_ids)
        {
            return Some(PdfLinkTarget::Page(page_num));
        }
    }
    None
}

fn dest_array_page(
    dest: &Array<'_>,
    page_obj_ids: &[Option<ObjectIdentifier>],
) -> Option<usize> {
    let first = dest.iter::<Object<'_>>().next()?;
    if let Object::Dict(page_dict) = first {
        let id = page_dict.obj_id()?;
        return page_obj_ids.iter().position(|p| *p == Some(id)).map(|i| i + 1);
    }
    None
}
