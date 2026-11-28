//! Turning text selection off for a whole subtree or window
//! ([`El::selection_enabled`](crate::El::selection_enabled)), with a way back in for the values
//! under it that people should still be able to copy.

use super::*;

impl El {
    /// Whether the [`El::selectable`] texts in this element and everything under it select,
    /// as SwiftUI's `.textSelection(.disabled)` does for a view's subtree. `false` turns them
    /// off: no I-beam, drag, double- or triple-click, Cmd+A (Ctrl+A elsewhere),
    /// [`Tx::select_text`] or [`Tx::select_all_text`], and no copy. They leave any
    /// [`El::selection_group`] they sit in, and a selection holding one of them clears at the
    /// next commit. `true` under an ancestor's `false` turns them back on for this subtree. A
    /// subtree that sets neither follows its nearest ancestor that did, and selectable texts
    /// select when none did. Unbuilt `virtual_rows` follow it too.
    ///
    /// It doesn't make text selectable by itself: texts still ask with [`El::selectable`]. One
    /// app setting reaches every text by setting this on the view's root:
    ///
    /// ```
    /// use rune::{El, col, text};
    ///
    /// let enabled = false;
    /// let _view: El = col()
    ///     .selection_enabled(enabled)
    ///     .child(text("A message body").selectable(true))
    ///     // An id people copy stays selectable whatever the setting says.
    ///     .child(text("ID 4f2a").selectable(true).selection_enabled(true));
    /// ```
    ///
    /// A text it turns off drops the [`Cursor::Text`] that [`El::selectable`] gave it; a cursor
    /// set with [`El::cursor`] stays. An [`El::selection_group`] with [`El::caret_browsing`]
    /// inside a `false` subtree doesn't take focus, since nothing in it can be selected.
    pub fn selection_enabled(mut self, on: bool) -> Self {
        self.cold_mut().selection_enabled = Some(on);
        self
    }

    /// Makes this element a page, as a web page is: every text inside it is [`El::selectable`]
    /// without saying so, and they all select as one [`El::selection_group`], taking in the
    /// groups inside it, so a drag from one text crosses into any other (a heading, a table cell,
    /// another message) and Cmd+C copies what it crossed. `false` leaves the texts inside this
    /// element as they say, for a control whose label isn't read as text (a button, a tab): kit's
    /// controls say it, and a [`El::window_drag`] band says it unless it says otherwise, so a
    /// press on a toolbar's title still moves the window. A text's own `selectable(true)` always
    /// selects; links still open, rows keep their presses, and a page's text shows the I-beam
    /// only where no element around it sets a cursor. Text fields and secure text are never
    /// touched, and an [`El::selection_enabled`]`(false)` subtree stays off.
    ///
    /// ```ignore
    /// col().select_texts(true).child(sidebar).child(main) // the whole window reads as a page
    /// ```
    pub fn select_texts(mut self, on: bool) -> Self {
        self.cold_mut().select_texts = Some(on);
        self
    }

    /// This element's own say on the page it is in ([`El::select_texts`]): what it said, else
    /// `false` for a [`El::window_drag`] band, whose words are where a press moves the window.
    fn page_say(&self) -> Option<bool> {
        self.cold.select_texts.or((self.window_drag_mode() == WindowDrag::Drag).then_some(false))
    }
}

/// Where an element stands toward a page ([`El::select_texts`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum TextPage {
    /// In no page.
    #[default]
    None,
    /// In a page, and its texts select by it.
    Selects,
    /// In a page, with its texts left as they say (`select_texts(false)`: a control's words).
    Leaves,
}

impl TextPage {
    /// The page `el` is in when this is its parent's: its own say first.
    pub(crate) fn inside(self, el: &El) -> TextPage {
        match (el.page_say(), self) {
            (Some(true), _) => TextPage::Selects,
            (Some(false), TextPage::None) => TextPage::None,
            (Some(false), _) => TextPage::Leaves,
            (None, page) => page,
        }
    }

    /// Whether `el`, under its parent's page `self`, is a selection group: an
    /// [`El::selection_group`] or a page, each in no page; a page takes in the groups and pages
    /// inside it.
    pub(crate) fn groups(self, el: &El) -> bool {
        (el.page_say() == Some(true) || el.flags.has(ElFlags::SELECTION_GROUP)) && self == TextPage::None
    }
}

/// Makes `text` selectable in a page whose texts select ([`El::select_texts`]), as
/// [`El::selectable`]`(true)` does but with no I-beam of its own: `Runtime::cursor` shows one
/// where no element around it sets a cursor. Secure text is never touched; the caller leaves a
/// text field's out.
pub(crate) fn apply_page(text: &mut Option<crate::cold::SharedBox<TextSpec>>, page: TextPage) {
    if page == TextPage::Selects && let Some(t) = text && !t.selectable && !t.redacted {
        t.selectable = true;
    }
}

/// Whether an element with `own` ([`El::selection_enabled`]) under a parent with `parent_off`
/// sits in a subtree whose selection is off.
#[inline(always)]
pub(crate) fn selection_off(own: Option<bool>, parent_off: bool) -> bool {
    own.map_or(parent_off, |on| !on)
}

/// Turns off `text`'s selection inside an off subtree, and the I-beam [`El::selectable`] gave
/// it. It writes the text only when it was selectable: an element built fresh each commit owns
/// its text, so only a memo's text flattened again copies it, as a redacted text does.
pub(crate) fn apply_selection_off(
    text: &mut Option<crate::cold::SharedBox<TextSpec>>,
    handlers: &mut crate::cold::Cold<Handlers>,
) {
    let Some(t) = text else { return };
    if !t.selectable { return; }
    let t: &mut TextSpec = t;
    t.selectable = false;
    if t.flags.has(crate::el::text_spec::TextFlags::SELECTABLE_CURSOR) && handlers.cursor == Some(Cursor::Text) {
        handlers.cursor = None;
    }
}
