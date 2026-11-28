//! `El::ghost`: faint text right after a field's caret, drawn only, as an editor's inline completion.
//!
//! An integration test, so it builds rune as a library: rune's own lib tests need one rustc of about 18 GB, over the
//! build machine's 10 GB a job.
use rune::render::{Instance, KIND_GLYPH};
use rune::{Color, Cx, El, Env, Runtime, TextEdit, TextStyle, col, text_input};

struct Form {
    field: TextEdit,
    ghost: String,
}

fn view(s: &Form, _: &mut Cx<Form>) -> El {
    col().size(300.0, 200.0).child(
        text_input(&s.field, TextStyle::new(14.0, 400.0))
            .key("field")
            .w(200.0)
            .ghost(s.ghost.clone(), Color::WHITE.alpha(0.4))
            .on_edit(|s: &mut Form| &mut s.field),
    )
}

/// A focused field holding TEXT, the caret at its end, with GHOST.
fn form(text: &str, ghost: &str) -> Runtime<Form> {
    let mut field = TextEdit::new(text);
    field.focused = true;
    field.set_caret(text.len());
    let mut rt = Runtime::new(Form { field, ghost: ghost.into() }, view, (300.0, 200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn glyphs(rt: &Runtime<Form>) -> Vec<Instance> {
    rt.instances.iter().filter(|i| i.params[1] == KIND_GLYPH).copied().collect()
}

fn content(rt: &Runtime<Form>) -> String {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some("field")).and_then(|e| e.text).unwrap()
}

/// Its glyphs stand right of the caret, on the caret's line, and nothing of the text moves: not its content, its
/// glyphs, the field's size nor the caret.
#[test]
fn a_ghost_draws_after_the_caret_and_moves_nothing_of_the_text() {
    let mut rt = form("thre", "");
    let (before, size, caret) = (glyphs(&rt), rt.presented("field").unwrap().0, rt.ime_area);
    assert_eq!(before.len(), 4);
    rt.update(|s, _| s.ghost = "ad".into());
    rt.frame(0.0);
    let after = glyphs(&rt);
    assert_eq!(after.len(), 6, "the two letters of the ghost");
    let ghost: Vec<&Instance> = after.iter().filter(|g| !before.iter().any(|b| b.rect == g.rect)).collect();
    assert_eq!(ghost.len(), 2, "the text's own glyphs stay where they were");
    // right of the caret, on its line: each letter's box at the corner it has once typed (its ink's width is the
    // raster's, which takes the pen's place within a pixel)
    let corner = |g: &Instance| [g.rect[0], g.rect[1]];
    let typed: Vec<[f32; 2]> = glyphs(&form("thread", "")).iter().skip(before.len()).map(corner).collect();
    assert_eq!(ghost.into_iter().map(corner).collect::<Vec<_>>(), typed, "where the letters typed stand");
    assert_eq!(rt.state.field.text, "thre", "never the text");
    assert_eq!(content(&rt), "thre", "never laid out with the text");
    assert_eq!(rt.presented("field").unwrap().0, size);
    assert_eq!(rt.ime_area, caret, "the caret stays where it was");
}

/// None with a selection, without the focus, or once the app takes it away.
#[test]
fn no_ghost_with_a_selection_or_without_the_focus() {
    let mut rt = form("thre", "ad");
    assert_eq!(glyphs(&rt).len(), 6);
    rt.update(|s, _| s.field.set_selection(0, 4));
    rt.frame(0.0);
    assert_eq!(glyphs(&rt).len(), 4, "a selection hides it");
    rt.update(|s, _| {
        s.field.set_caret(4);
        s.field.focused = false;
    });
    rt.frame(0.0);
    assert_eq!(glyphs(&rt).len(), 4, "another field has the keyboard");
    rt.update(|s, _| {
        s.field.focused = true;
        s.ghost.clear();
    });
    rt.frame(0.0);
    assert_eq!(glyphs(&rt).len(), 4, "the app took it away");
}

/// A ghost longer than the room left stays on one line, cut at the field's edge: the field does not grow a line.
#[test]
fn a_long_ghost_stays_on_its_line_cut_at_the_fields_edge() {
    let mut rt = form("thre", "");
    let (size, before) = (rt.presented("field").unwrap().0, glyphs(&rt));
    rt.update(|s, _| s.ghost = "ad and then a long tail of words that runs far past the field's right edge".into());
    rt.frame(0.0);
    assert_eq!(rt.presented("field").unwrap().0, size, "no second line");
    let right = size[0] + size[2];
    let ghost: Vec<Instance> = glyphs(&rt).into_iter().filter(|g| !before.iter().any(|b| b.rect == g.rect)).collect();
    assert!(ghost.iter().any(|g| g.rect[0] + g.rect[2] > right), "the ghost runs past the edge");
    assert!(ghost.iter().all(|g| g.clip[2] <= right + 0.5), "and is cut there");
    // A glyph's rect is its ink, so its bottom is not the baseline (an apostrophe ends high, a `g` low): one line is
    // all the ink within one line's height, where a second line would add a line's height of 14 px type.
    let top = ghost.iter().map(|g| g.rect[1]).fold(f32::MAX, f32::min);
    let bottom = ghost.iter().map(|g| g.rect[1] + g.rect[3]).fold(f32::MIN, f32::max);
    assert!(bottom - top < 24.0, "on one line: its ink spans {top}..{bottom}");
}
