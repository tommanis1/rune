//! Background `hayro` PDF page rasterizer & bounded LRU `rune::Pixels` cache.
//!
//! Every page holds a lightweight `rune::Pixels` handle (zero GPU/CPU pixel bytes until populated).
//! Visible pages are rasterized on a small background thread pool and pushed directly into
//! [`rune::Pixels::set`], which automatically wakes only the window showing that page on the
//! next GPU frame — with zero full-view rebuilds during scrolling! When far-offscreen pages
//! exceed the LRU cap, their pixel buffer is cleared (`pixels.set(0, 0, Vec::new())`) while
//! preserving the handle identity so scrolling back refills the exact mounted element cleanly.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

use crate::doc::PdfDoc;

/// Maximum number of full-resolution page pixel buffers kept populated per viewer state.
const MAX_POPULATED_PAGES: usize = 16;
/// Maximum rasterized pixel dimension on either axis (safe for all desktop & mobile GPUs).
const MAX_RASTER_SIDE: f32 = 2200.0;
/// Maximum pending jobs in the shared worker queue (oldest offscreen jobs dropped first).
const MAX_PENDING_JOBS: usize = 24;

#[derive(Clone)]
struct RenderJob {
    doc: Arc<PdfDoc>,
    page_idx: usize,
    scale: f32,
    bucket: u16,
    pixels: rune::Pixels,
    done_bucket: Arc<Mutex<Option<u16>>>,
}

struct WorkerQueue {
    jobs: Mutex<VecDeque<RenderJob>>,
    wake: Condvar,
}

fn worker_pool() -> &'static Arc<WorkerQueue> {
    static POOL: OnceLock<Arc<WorkerQueue>> = OnceLock::new();
    POOL.get_or_init(|| {
        let q = Arc::new(WorkerQueue {
            jobs: Mutex::new(VecDeque::new()),
            wake: Condvar::new(),
        });
        for idx in 0..2 {
            let q2 = q.clone();
            let _ = std::thread::Builder::new()
                .name(format!("rune-pdf-render-{idx}"))
                .spawn(move || worker_loop(q2));
        }
        q
    })
}

fn worker_loop(queue: Arc<WorkerQueue>) {
    loop {
        let job = {
            let mut guard = queue.jobs.lock().unwrap_or_else(|e| e.into_inner());
            while guard.is_empty() {
                guard = queue.wake.wait(guard).unwrap_or_else(|e| e.into_inner());
            }
            // Pop from the back (LIFO) so the most recently visible page always renders first.
            guard.pop_back()
        };
        let Some(job) = job else { continue };
        if render_page_into(&job.doc, job.page_idx, job.scale, &job.pixels) {
            *job.done_bucket.lock().unwrap_or_else(|e| e.into_inner()) = Some(job.bucket);
        }
    }
}

fn enqueue_job(job: RenderJob) {
    let q = worker_pool();
    let mut guard = q.jobs.lock().unwrap_or_else(|e| e.into_inner());
    // Deduplicate: upgrade an existing pending job for the same (doc, page) rather than queuing stale scales.
    if let Some(pos) = guard
        .iter()
        .position(|j| j.doc.id == job.doc.id && j.page_idx == job.page_idx)
    {
        guard.remove(pos);
    }
    while guard.len() >= MAX_PENDING_JOBS {
        guard.pop_front();
    }
    guard.push_back(job);
    q.wake.notify_one();
}

/// Synchronously rasterize `page_idx` of `doc` at `raw_scale` into `pixels`.
pub(crate) fn render_page_into(
    doc: &PdfDoc,
    page_idx: usize,
    raw_scale: f32,
    pixels: &rune::Pixels,
) -> bool {
    let Some(page) = doc.raw_pdf().pages().get(page_idx) else {
        return false;
    };
    let (w_pt, h_pt) = page.render_dimensions();
    if w_pt < 1.0 || h_pt < 1.0 {
        return false;
    }
    let max_dim = w_pt.max(h_pt);
    let capped_scale = raw_scale.clamp(0.25, 4.0).min(MAX_RASTER_SIDE / max_dim);
    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let render_settings = RenderSettings::default();
    let pixmap = hayro::render(
        page,
        &cache,
        &interp,
        &render_settings,
        &PixmapSettings {
            x_scale: capped_scale,
            y_scale: capped_scale,
            bg_color: WHITE,
        },
    );
    let w = u32::from(pixmap.width());
    let h = u32::from(pixmap.height());
    if w == 0 || h == 0 {
        return false;
    }
    // `bg_color: WHITE` guarantees every pixel has alpha = 255, so premultiplied RGBA == straight RGBA.
    let rgba = pixmap.data_as_u8_slice().to_vec();
    pixels.set(w, h, rgba);
    true
}

/// Quantize a physical raster scale factor into coarse buckets (~5% steps) so tiny layout jitter
/// never triggers redundant PDF re-renders.
pub(crate) fn scale_bucket(scale: f32) -> u16 {
    (scale.clamp(0.25, 4.0) * 20.0).round() as u16
}

struct PageSlot {
    pixels: rune::Pixels,
    requested_bucket: Option<u16>,
    done_bucket: Arc<Mutex<Option<u16>>>,
    last_used: u64,
    populated: bool,
}

/// Per-viewer LRU cache of rendered page `rune::Pixels` handles.
#[derive(Default)]
pub struct PageCache {
    doc_id: u64,
    tick: u64,
    slots: HashMap<usize, PageSlot>,
}

impl std::fmt::Debug for PageCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageCache")
            .field("doc_id", &self.doc_id)
            .field("handles", &self.slots.len())
            .finish()
    }
}

impl PageCache {
    /// Reset the cache when switching to a different document revision.
    pub fn clear(&mut self) {
        self.doc_id = 0;
        self.slots.clear();
    }

    /// Return the stable `Pixels` handle for `page_idx` without scheduling a render (0 GPU bytes until populated).
    pub fn handle(&mut self, doc_id: u64, page_idx: usize) -> rune::Pixels {
        if self.doc_id != doc_id {
            self.doc_id = doc_id;
            self.slots.clear();
        }
        self.slots
            .entry(page_idx)
            .or_insert_with(|| PageSlot {
                pixels: rune::Pixels::new(),
                requested_bucket: None,
                done_bucket: Arc::new(Mutex::new(None)),
                last_used: 0,
                populated: false,
            })
            .pixels
            .clone()
    }

    /// Return the `Pixels` handle for `page_idx`, scheduling a background render (or running
    /// synchronously in headless mode) if the requested scale bucket isn't yet ready.
    pub fn page_pixels(&mut self, doc: &Arc<PdfDoc>, page_idx: usize, raster_scale: f32) -> rune::Pixels {
        if self.doc_id != doc.id {
            self.doc_id = doc.id;
            self.slots.clear();
        }
        self.tick += 1;
        let now = self.tick;
        let bucket = scale_bucket(raster_scale);
        let slot = self.slots.entry(page_idx).or_insert_with(|| PageSlot {
            pixels: rune::Pixels::new(),
            requested_bucket: None,
            done_bucket: Arc::new(Mutex::new(None)),
            last_used: now,
            populated: false,
        });
        slot.last_used = now;
        let already_done = *slot.done_bucket.lock().unwrap_or_else(|e| e.into_inner());
        let needs_render = already_done != Some(bucket) && slot.requested_bucket != Some(bucket);
        let px = slot.pixels.clone();
        if needs_render {
            slot.requested_bucket = Some(bucket);
            slot.populated = true;
            if rune::is_headless() {
                if render_page_into(doc, page_idx, raster_scale, &px) {
                    *slot.done_bucket.lock().unwrap_or_else(|e| e.into_inner()) = Some(bucket);
                }
            } else {
                enqueue_job(RenderJob {
                    doc: doc.clone(),
                    page_idx,
                    scale: raster_scale,
                    bucket,
                    pixels: px.clone(),
                    done_bucket: slot.done_bucket.clone(),
                });
            }
        }
        self.evict_lru(page_idx);
        px
    }

    fn evict_lru(&mut self, keep_page: usize) {
        let populated_count = self.slots.values().filter(|s| s.populated).count();
        if populated_count <= MAX_POPULATED_PAGES {
            return;
        }
        let mut to_evict = populated_count - MAX_POPULATED_PAGES;
        while to_evict > 0 {
            let oldest = self
                .slots
                .iter()
                .filter(|(idx, s)| s.populated && **idx != keep_page)
                .min_by_key(|(_, s)| s.last_used)
                .map(|(&idx, _)| idx);
            let Some(idx) = oldest else { break };
            if let Some(slot) = self.slots.get_mut(&idx) {
                // Free CPU/GPU bitmap memory while keeping the Pixels handle alive for future scroll-back!
                slot.pixels.set(0, 0, Vec::new());
                slot.populated = false;
                slot.requested_bucket = None;
                *slot.done_bucket.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            to_evict -= 1;
        }
    }
}
