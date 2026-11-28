//! `markdown::events`: the stream the Markdown draws from, for another reader of its words. A paragraph's line
//! that opens with `N. ` is a list's item there, as it is drawn, where pulldown-cmark alone keeps it in the paragraph
//! (CommonMark lets only `1.` interrupt one).
use pulldown_cmark::{Event, Options, Parser, Tag};
use rune_kit::markdown;

fn lists<'a>(events: impl Iterator<Item = Event<'a>>) -> Vec<Option<u64>> {
    events.filter_map(|e| match e { Event::Start(Tag::List(start)) => Some(start), _ => None }).collect()
}

#[test]
fn a_paragraphs_numbered_line_is_a_list_in_the_stream_drawn() {
    let src = "intro\n2. two\n";
    assert_eq!(lists(Parser::new_ext(src, Options::empty())), Vec::<Option<u64>>::new(), "pulldown-cmark keeps it in the paragraph");
    assert_eq!(lists(markdown::events(src).map(|(e, _)| e)), [Some(2)], "the drawn stream makes it a list");
    let drawn = markdown::parse(src);
    assert_eq!(drawn.len(), 2, "the parse draws a paragraph and a list: {drawn:?}");
}
