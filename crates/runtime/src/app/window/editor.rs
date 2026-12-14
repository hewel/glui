use std::{borrow::Cow, ops::Range};

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Text,
    Multiline,
    Password,
    Number,
}

impl From<&str> for Mode {
    fn from(value: &str) -> Self {
        match value {
            "multiline" => Self::Multiline,
            "password" => Self::Password,
            "number" => Self::Number,
            _ => Self::Text,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Edit {
    Typing,
    Backspace,
    Delete,
    Separate,
}

#[derive(Clone, Copy)]
pub(super) enum Move {
    Previous,
    Next,
    PreviousWord,
    NextWord,
    Start,
    End,
    DocumentStart,
    DocumentEnd,
    Line(i32),
}

struct Snapshot {
    text: String,
    anchor: usize,
    caret: usize,
}

impl Snapshot {
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
}

const HISTORY_LIMIT: usize = 100;

pub(super) struct Editor {
    current: Snapshot,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    group: Option<Edit>,
    column: Option<usize>,
    vertical: Option<(usize, i32)>,
    revision: u64,
}

impl Editor {
    pub(super) fn new(value: &str) -> Self {
        Self {
            current: Snapshot {
                text: value.to_owned(),
                anchor: value.len(),
                caret: value.len(),
            },
            undo: Vec::new(),
            redo: Vec::new(),
            group: None,
            column: None,
            vertical: None,
            revision: 0,
        }
    }

    // A controlled field may normalize an edit or be replaced independently of the editor.
    pub(super) fn sync(&mut self, value: &str) {
        if self.current.text != value {
            self.current.text.clear();
            self.current.text.push_str(value);
            // An updated controlled value still belongs to this logical field.
            // Only the redo branch diverged; unmount drops the whole editor.
            self.redo.clear();
            self.end_group();
            self.revision += 1;
            self.set_selection(self.current.anchor, self.current.caret);
        }
    }

    pub(super) fn text(&self) -> &str {
        &self.current.text
    }

    pub(super) fn selection(&self) -> (usize, usize) {
        (self.current.anchor, self.current.caret)
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    pub(super) fn selected_text(&self) -> &str {
        &self.text()[self.current.range()]
    }

    pub(super) fn end_group(&mut self) {
        self.group = None;
        self.column = None;
        self.vertical = None;
    }

    fn set_selection(&mut self, anchor: usize, caret: usize) {
        self.current.anchor = boundary(self.text(), anchor);
        self.current.caret = boundary(self.text(), caret);
    }

    pub(super) fn place(&mut self, position: usize, extend: bool) {
        self.end_group();
        let anchor = if extend {
            self.current.anchor
        } else {
            position
        };
        self.set_selection(anchor, position);
    }

    pub(super) fn select_all(&mut self) {
        self.end_group();
        self.set_selection(0, self.text().len());
    }

    pub(super) fn select_word(&mut self, position: usize) {
        self.end_group();
        let position = boundary(self.text(), position);
        let selected = self
            .text()
            .split_word_bound_indices()
            .find(|(start, segment)| *start <= position && position < start + segment.len())
            .or_else(|| self.text().split_word_bound_indices().next_back());
        if let Some((start, word)) = selected {
            self.set_selection(start, start + word.len());
        }
    }

    pub(super) fn vertical_target(&self, lines: i32) -> (usize, i32) {
        self.vertical
            .map_or((self.current.caret, lines), |(from, distance)| {
                (from, distance.saturating_add(lines))
            })
    }

    pub(super) fn move_caret(&mut self, movement: Move, extend: bool, visual: Option<usize>) {
        let caret = self.current.caret;
        let range = self.current.range();
        self.group = None;
        if let Move::Line(lines) = movement {
            self.vertical = visual
                .filter(|position| *position != caret)
                .map(|_| self.vertical_target(lines));
        } else {
            self.column = None;
            self.vertical = None;
        }
        let value = &self.current.text;
        let (line_start, line_end) = line_range(value, caret);
        let position = match movement {
            _ if visual.is_some() && !matches!(movement, Move::Line(_)) => visual.unwrap(),
            Move::Previous if !extend && !range.is_empty() => range.start,
            Move::Next if !extend && !range.is_empty() => range.end,
            Move::Previous => previous(value, caret),
            Move::Next => next(value, caret),
            Move::PreviousWord => previous_word(value, caret),
            Move::NextWord => next_word(value, caret),
            Move::Start => line_start,
            Move::End => line_end,
            Move::DocumentStart => 0,
            Move::DocumentEnd => value.len(),
            Move::Line(direction) => {
                let column = *self
                    .column
                    .get_or_insert_with(|| value[line_start..caret].graphemes(true).count());
                visual.unwrap_or_else(|| {
                    line_position(value, line_start, line_end, direction, column)
                })
            }
        };
        let anchor = if extend {
            self.current.anchor
        } else {
            position
        };
        self.set_selection(anchor, position);
    }

    pub(super) fn fill(&mut self, value: &str, mode: Mode) -> bool {
        self.select_all();
        if value.is_empty() {
            self.cut_selection(mode)
        } else {
            self.insert(value, mode, Edit::Separate)
        }
    }

    pub(super) fn insert(&mut self, value: &str, mode: Mode, edit: Edit) -> bool {
        let value = clean(value, mode);
        !value.is_empty() && self.replace(self.current.range(), &value, mode, edit)
    }

    pub(super) fn delete(&mut self, backward: bool, word: bool, mode: Mode) -> bool {
        let mut range = self.current.range();
        let edit = match (range.is_empty(), word, backward) {
            (true, false, true) => Edit::Backspace,
            (true, false, false) => Edit::Delete,
            _ => Edit::Separate,
        };
        if range.is_empty() {
            if backward {
                range.start = if word {
                    previous_word(self.text(), range.start)
                } else {
                    previous(self.text(), range.start)
                };
            } else {
                range.end = if word {
                    next_word(self.text(), range.end)
                } else {
                    next(self.text(), range.end)
                };
            }
        }
        self.replace(range, "", mode, edit)
    }

    pub(super) fn cut_selection(&mut self, mode: Mode) -> bool {
        self.replace(self.current.range(), "", mode, Edit::Separate)
    }

    pub(super) fn delete_surrounding(&mut self, before: usize, after: usize, mode: Mode) -> bool {
        let selected = self.current.range();
        let start = boundary(self.text(), selected.start.saturating_sub(before));
        let end = boundary_up(self.text(), selected.end.saturating_add(after));
        if start == selected.start && end == selected.end {
            return false;
        }
        let (anchor, caret) = self.selection();
        let shift = selected.start - start;
        let keep = self.selected_text().to_owned();
        if !self.replace(start..end, &keep, mode, Edit::Separate) {
            return false;
        }
        self.set_selection(anchor - shift, caret - shift);
        true
    }

    fn replace(&mut self, range: Range<usize>, value: &str, mode: Mode, mut edit: Edit) -> bool {
        if self.text()[range.clone()] == *value {
            return false;
        }
        // Replacing a selection is its own unit, not a continuation of typing.
        if !self.current.range().is_empty() {
            edit = Edit::Separate;
        }
        if mode == Mode::Number
            && !is_number(
                self.text()[..range.start]
                    .chars()
                    .chain(value.chars())
                    .chain(self.text()[range.end..].chars()),
            )
        {
            return false;
        }
        let group = (edit != Edit::Separate).then_some(edit);
        if group.is_none() || self.group != group {
            push_history(
                &mut self.undo,
                Snapshot {
                    text: self.current.text.clone(),
                    anchor: self.current.anchor,
                    caret: self.current.caret,
                },
            );
        }
        self.redo.clear();
        self.group = group;
        self.column = None;
        self.vertical = None;
        let caret = range.start + value.len();
        self.current.text.replace_range(range, value);
        self.revision += 1;
        // An insertion can join two graphemes (for example via a ZWJ).
        let caret = boundary_up(self.text(), caret);
        self.set_selection(caret, caret);
        true
    }

    pub(super) fn history(&mut self, redo: bool) -> bool {
        self.end_group();
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some(snapshot) = from.pop() else {
            return false;
        };
        push_history(to, std::mem::replace(&mut self.current, snapshot));
        self.revision += 1;
        true
    }
}

fn push_history(history: &mut Vec<Snapshot>, entry: Snapshot) {
    if history.len() == HISTORY_LIMIT {
        history.remove(0);
    }
    history.push(entry);
}

fn boundary(value: &str, byte: usize) -> usize {
    let byte = value.floor_char_boundary(byte);
    let mut cursor = GraphemeCursor::new(byte, value.len(), true);
    if cursor
        .is_boundary(value, 0)
        .expect("complete grapheme input")
    {
        byte
    } else {
        cursor
            .prev_boundary(value, 0)
            .expect("complete grapheme input")
            .unwrap_or(0)
    }
}

fn boundary_up(value: &str, byte: usize) -> usize {
    let byte = value.ceil_char_boundary(byte);
    let mut cursor = GraphemeCursor::new(byte, value.len(), true);
    if cursor
        .is_boundary(value, 0)
        .expect("complete grapheme input")
    {
        byte
    } else {
        cursor
            .next_boundary(value, 0)
            .expect("complete grapheme input")
            .unwrap_or(value.len())
    }
}

fn previous(value: &str, byte: usize) -> usize {
    value[..byte]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(start, _)| start)
}

fn next(value: &str, byte: usize) -> usize {
    byte + value[byte..].graphemes(true).next().map_or(0, str::len)
}

fn previous_word(value: &str, byte: usize) -> usize {
    value
        .unicode_word_indices()
        .take_while(|(start, _)| *start < byte)
        .last()
        .map_or(0, |(start, _)| start)
}

fn next_word(value: &str, byte: usize) -> usize {
    value
        .unicode_word_indices()
        .map(|(start, word)| start + word.len())
        .find(|end| *end > byte)
        .unwrap_or(value.len())
}

fn line_range(value: &str, byte: usize) -> (usize, usize) {
    let start = value[..byte].rfind('\n').map_or(0, |at| at + 1);
    let end = value[byte..].find('\n').map_or(value.len(), |at| byte + at);
    (start, end)
}

fn line_position(value: &str, start: usize, end: usize, direction: i32, column: usize) -> usize {
    let (start, end) = if direction < 0 {
        if start == 0 {
            return 0;
        }
        line_range(value, start - 1)
    } else {
        if end == value.len() {
            return end;
        }
        line_range(value, end + 1)
    };
    value[start..end]
        .grapheme_indices(true)
        .nth(column)
        .map_or(end, |(byte, _)| start + byte)
}

fn clean(value: &str, mode: Mode) -> Cow<'_, str> {
    let multiline = mode == Mode::Multiline;
    if !value
        .chars()
        .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\t')))
    {
        return Cow::Borrowed(value);
    }
    let mut chars = value.chars().peekable();
    let mut cleaned = String::with_capacity(value.len());
    while let Some(c) = chars.next() {
        match c {
            '\r' if multiline => {
                chars.next_if_eq(&'\n');
                cleaned.push('\n');
            }
            '\n' | '\t' if multiline => cleaned.push(c),
            _ if !c.is_control() => cleaned.push(c),
            _ => {}
        }
    }
    Cow::Owned(cleaned)
}

fn is_number(chars: impl Iterator<Item = char>) -> bool {
    let mut decimal = false;
    for (i, c) in chars.enumerate() {
        match c {
            '0'..='9' => {}
            '+' | '-' if i == 0 => {}
            '.' if !decimal => decimal = true,
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_and_undo_respect_whole_graphemes_and_selection_direction() {
        let mut editor = Editor::new("a👩🏽‍💻e\u{301}界");
        editor.move_caret(Move::Previous, true, None);
        editor.move_caret(Move::Previous, true, None);
        assert_eq!(editor.selected_text(), "e\u{301}界");
        assert!(editor.insert("日本", Mode::Text, Edit::Separate));
        assert_eq!(editor.text(), "a👩🏽‍💻日本");
        assert!(editor.history(false));
        assert_eq!(editor.selected_text(), "e\u{301}界");
        assert!(editor.history(true));
        editor.place("a👩🏽‍💻".len(), false);
        assert!(editor.delete(true, false, Mode::Text));
        assert_eq!(editor.text(), "a日本");
        assert!(!editor.history(true));
    }

    #[test]
    fn typing_undo_does_not_erase_an_ime_replacement() {
        let mut editor = Editor::new("hello 世界");
        editor.select_word(7);
        assert!(editor.insert("大", Mode::Text, Edit::Separate));
        assert!(editor.insert("!", Mode::Text, Edit::Typing));
        assert!(editor.insert("?", Mode::Text, Edit::Typing));
        assert!(editor.history(false));
        assert_eq!(editor.text(), "hello 大界");
        assert!(editor.history(false));
        assert_eq!(editor.selected_text(), "世");
    }

    #[test]
    fn multiline_paste_normalizes_line_endings_and_walks_shorter_lines() {
        let mut editor = Editor::new("");
        assert!(editor.insert("abcd\r\n中\refgh", Mode::Multiline, Edit::Separate));
        assert_eq!(editor.text(), "abcd\n中\nefgh");
        editor.move_caret(Move::Line(-1), false, None);
        assert_eq!(editor.selection().1, "abcd\n中".len());
        editor.move_caret(Move::Line(-1), false, None);
        assert_eq!(editor.selection().1, 4);
    }

    #[test]
    fn numeric_replacement_accepts_intermediate_values_but_not_invalid_paste() {
        let mut editor = Editor::new("-1.25");
        editor.place(2, false);
        assert!(!editor.insert(".", Mode::Number, Edit::Typing));
        assert!(!editor.insert("oops", Mode::Number, Edit::Separate));
        editor.select_all();
        assert!(editor.insert("-.", Mode::Number, Edit::Typing));
        assert!(editor.insert("5", Mode::Number, Edit::Typing));
        assert_eq!(editor.text(), "-.5");
    }

    #[test]
    fn ime_delete_surrounding_preserves_selection_and_utf8() {
        let mut editor = Editor::new("x👋文🧪z");
        editor.place("x👋".len(), false);
        editor.place("x👋文".len(), true);
        assert!(editor.delete_surrounding(4, 4, Mode::Text));
        assert_eq!(editor.text(), "x文z");
        assert_eq!(editor.selected_text(), "文");
    }
}
