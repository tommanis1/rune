//! What a modal focuses when it opens (`modal_focus.rs` `modal_initial_focus`): rune-kit's Dialog is a header with
//! Close, then the body, and no field in it asks for focus. It opens on its first text field, so the first key goes
//! into it; with no field, on its first Tab stop (Close) as before; an `autofocus` control still wins (proto-window,
//! N-1446 p2527, 1: in New project, New agent and Add a repository he had to click the field before typing).
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, TextEdit, TextStyle, col, el, row, text_input};

#[derive(Default)]
struct Form {
    open: bool,
    fields: bool,
    cancel_first: bool,
    name: TextEdit,
    path: TextEdit,
}

fn button(key: &str) -> El {
    el().key(key).size(30.0, 30.0).focusable(true).role("button")
}

fn field(edit: &TextEdit, key: &str, f: fn(&mut Form) -> &mut TextEdit) -> El {
    text_input(edit, TextStyle::new(14.0, 400.0)).key(key).size(120.0, 30.0).on_edit(f)
}

fn view(s: &Form, _: &mut Cx<Form>) -> El {
    let mut cancel = button("cancel").on_press(|s: &mut Form| s.open = false);
    if s.cancel_first {
        cancel = cancel.autofocus();
    }
    let body = col()
        .key("body")
        .children(s.fields.then(|| field(&s.name, "name", |s| &mut s.name)))
        .children(s.fields.then(|| field(&s.path, "path", |s| &mut s.path)))
        .child(cancel);
    col()
        .key("root")
        .size(300.0, 300.0)
        .child(button("opener").on_press(|s: &mut Form| s.open = true))
        .children(s.open.then(|| {
            col()
                .key("dialog")
                .absolute(100.0, 0.0)
                .size(180.0, 200.0)
                .modal(true, |s: &mut Form| s.open = false)
                .child(row().key("header").child(button("close").on_press(|s: &mut Form| s.open = false)))
                .child(body)
        }))
}

fn focused(rt: &Runtime<Form>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn press(rt: &mut Runtime<Form>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(0.0);
}

#[test]
fn a_dialog_opens_on_its_first_text_field_after_its_close_button() {
    for (fields, cancel_first, opens_on) in [(true, false, "name"), (false, false, "close"), (true, true, "cancel")] {
        let mut rt = Runtime::new(Form { fields, cancel_first, ..Form::default() }, view, (300.0, 300.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let (x, y) = rt.find("opener").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.0);
        assert!(rt.state.open);
        assert_eq!(focused(&rt).as_deref(), Some(opens_on), "fields {fields}, autofocus on Cancel {cancel_first}");
        if opens_on == "name" {
            press(&mut rt, Key::Text("t".into()));
            assert_eq!((rt.state.name.text.as_str(), rt.state.path.text.as_str()), ("t", ""), "the first key goes into the first field");
            press(&mut rt, Key::Escape);
            assert!(!rt.state.open, "Escape closes it");
            assert_eq!(focused(&rt).as_deref(), Some("opener"), "and focus goes back to the opener");
        }
    }
}
