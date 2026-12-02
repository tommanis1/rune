//! Native pure-Rust PDF viewer for Rune (`hayro` rasterizer + text extraction + GPU `rune::Pixels` cache).
//!
//! Renders PDFs natively inside Rune's element tree with zero WebView2 and zero `pdf.js`, so
//! application overlays (such as comment composers, popups, and menus) float directly on top of
//! PDF pages identically on Windows, Linux, macOS, and Android.

pub mod doc;
pub mod render;
pub mod view;

pub use doc::{GlyphBox, PageMeta, PageText, PdfDoc, PdfLink, PdfLinkTarget, SearchHit, SelectionGeometry};
pub use render::PageCache;
pub use view::{
    ActiveSelection, PdfAction, PdfAreaPick, PdfColorPreset, PdfMark, PdfMarkKind, PdfTextPick, PdfViewState,
    ZoomMode, view,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// Build a minimal valid single-page PDF containing two lines of Helvetica text.
    fn sample_pdf_bytes() -> Vec<u8> {
        let stream = b"BT /F1 14 Tf 72 720 Td (Hello Rune PDF) Tj 0 -22 Td (Second line verification) Tj ET";
        let mut out = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n");
        let mut offsets = vec![0usize];

        let mut push_obj = |body: &[u8]| {
            offsets.push(out.len());
            out.extend_from_slice(body);
        };
        push_obj(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        push_obj(b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n");
        push_obj(b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n");
        push_obj(b"4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n");
        let obj5 = format!(
            "5 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
            stream.len(),
            std::str::from_utf8(stream).unwrap()
        );
        push_obj(obj5.as_bytes());

        let xref_pos = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
        for off in &offsets[1..] {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n", offsets.len()).as_bytes(),
        );
        out
    }

    #[test]
    fn parses_extracts_text_hit_tests_searches_and_renders_pdf() {
        let doc = Arc::new(PdfDoc::from_bytes(Arc::new(sample_pdf_bytes())).expect("parse sample PDF"));
        assert_eq!(doc.page_count(), 1);
        let meta = doc.page_meta(0).unwrap();
        assert!((meta.width_pt - 612.0).abs() < 0.5);
        assert!((meta.height_pt - 792.0).abs() < 0.5);

        // Text extraction & line separation
        let pt = doc.page_text(0);
        assert!(pt.plain_text.contains("Hello Rune PDF"), "extracted: {:?}", pt.plain_text);
        assert!(pt.plain_text.contains("Second line verification"), "extracted: {:?}", pt.plain_text);
        assert!(!pt.glyphs.is_empty());

        // Word selection & PDF↔page-pt coordinate roundtrip
        let rune_idx = pt
            .glyphs
            .iter()
            .position(|g| pt.plain_text[g.byte_start..].starts_with("Rune"))
            .expect("Rune glyph");
        let (w_lo, w_hi) = pt.word_bounds(rune_idx);
        let sel = pt.selection(meta, w_lo, w_hi).expect("selection geometry");
        assert_eq!(sel.quote, "Rune");
        assert_eq!(sel.rects_pt.len(), 1);
        assert_eq!(sel.rects_pdf.len(), 1);
        let roundtrip = meta.pdf_rect_to_page_pt(sel.rects_pdf[0]);
        for i in 0..4 {
            assert!((roundtrip[i] - sel.rects_pt[0][i]).abs() < 0.3, "coord mismatch at {i}: {roundtrip:?} vs {:?}", sel.rects_pt[0]);
        }

        // Hit testing on the Rune glyph center
        let r = sel.rects_pt[0];
        let hit = pt.hit_test(0.5 * (r[0] + r[2]), 0.5 * (r[1] + r[3])).expect("hit test");
        assert!(hit >= w_lo && hit <= w_hi);

        // Case-insensitive search
        let hits = doc.search("rune pdf");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page, 1);

        // Area text extraction
        let pad_area = [r[0] - 4.0, r[1] - 4.0, r[2] + 4.0, r[3] + 4.0];
        assert!(pt.text_in_area(pad_area).contains("Rune"));

        // Synchronous rasterization into rune::Pixels
        let pixels = rune::Pixels::new();
        assert!(render::render_page_into(&doc, 0, 1.0, &pixels));
        assert_eq!(pixels.size(), (612, 792));
    }

    #[test]
    fn mounts_native_pdf_viewer_in_headless_rune_runtime_with_marks_and_toolbar() {
        struct Host {
            pdf: PdfViewState,
            marks: Vec<PdfMark>,
            actions: Vec<PdfAction>,
            kit: rune_kit::Kit,
        }
        fn build_view(s: &Host, _cx: &mut rune::Cx<Host>) -> rune::El {
            view(
                s,
                "test-pdf",
                |h| &h.pdf,
                |h| &mut h.pdf,
                &s.marks,
                |h, act, _| h.actions.push(act),
                &s.kit,
            )
        }
        let doc = Arc::new(PdfDoc::from_bytes(Arc::new(sample_pdf_bytes())).expect("parse"));
        let mut pdf = PdfViewState::default();
        pdf.set_doc("/test/sample.pdf", doc);
        let mark = PdfMark {
            id: "n1".into(),
            page: 1,
            color: PdfColorPreset::Yellow.color(),
            kind: PdfMarkKind::Text { rects_pdf: vec![[72.0, 716.0, 160.0, 734.0]] },
            has_comment: true,
            focused: true,
            tooltip: "Check phrasing".into(),
        };
        let host = Host { pdf, marks: vec![mark], actions: Vec::new(), kit: rune_kit::Kit::neutral(true) };
        let mut rt = rune::Runtime::new(host, build_view, (900.0, 700.0), rune::Env::default());
        rt.frame(0.0);
        assert!(rt.presented("test-pdf-p-1").is_some(), "page 1 rendered natively");
        assert!(rt.presented("test-pdf-mark-n1").is_some(), "saved highlight keyed natively");
        assert!(rt.presented("test-pdf-mark-n1-pip").is_some(), "comment pip rendered natively");
        assert!(rt.presented("test-pdf-tools").is_some(), "native bottom toolbar rendered");
        assert!(rt.web_surfaces().is_empty(), "zero WebView2 surfaces");
    }
}
