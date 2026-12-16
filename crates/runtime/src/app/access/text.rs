use std::collections::HashMap;

use accesskit::{Node, NodeId, Role, TextDirection, TextPosition, TextSelection};
use unicode_segmentation::UnicodeSegmentation;

use super::SemanticId;
use crate::app::{NodeId as ViewId, Scene};

/// Stable per-line/chunk IDs live at the opposite end of the runtime ID space.
/// IDs of removed runs are never recycled, so a stale selection cannot target
/// an unrelated editor.
pub(super) struct Runs {
    ids: HashMap<ViewId, Vec<NodeId>>,
    pub(super) synthetic: super::Synthetic,
}

impl Default for Runs {
    fn default() -> Self {
        Self {
            ids: HashMap::new(),
            synthetic: super::Synthetic::default(),
        }
    }
}

impl Runs {
    pub(super) fn reset(&mut self) {
        self.ids.clear();
        self.synthetic.clear();
    }

    pub(super) fn prune(&mut self, scene: &Scene) {
        self.ids.retain(|id, _| {
            scene
                .node(*id)
                .is_some_and(|node| node.supports_selection())
                && !super::is_private(scene, *id)
        });
    }

    pub(super) fn append(
        &mut self,
        nodes: &mut Vec<(SemanticId, Node)>,
        parent: usize,
        text: &str,
        selection: Option<(usize, usize)>,
        direction: TextDirection,
    ) {
        let ids = self.ids.entry(nodes[parent].0.0).or_default();
        let synthetic = &mut self.synthetic;
        let mut previous = None::<(usize, bool)>;
        let mut ordinal = 0;
        let mut anchor = None;
        let mut focus = None;
        let selection = selection.unwrap_or((text.len(), text.len()));
        for_each_run(text, |run| {
            let id = ids.get(ordinal).copied().unwrap_or_else(|| {
                let id = synthetic.allocate();
                ids.push(id);
                id
            });
            ordinal += 1;
            let mut semantic = Node::new(Role::TextRun);
            semantic.set_value(run.text);
            semantic.set_text_direction(direction);
            if let Some((index, false)) = previous {
                nodes[index].1.set_next_on_line(id);
                semantic.set_previous_on_line(nodes[index].0);
            }
            for (byte, position) in [(selection.0, &mut anchor), (selection.1, &mut focus)] {
                if byte >= run.start && byte <= run.start + run.text.len() {
                    *position = Some(TextPosition {
                        node: id,
                        character_index: byte_to_character(&run.lengths, byte - run.start),
                    });
                }
            }
            semantic.set_character_lengths(run.lengths);
            semantic.set_word_starts(run.word_starts);
            previous = Some((nodes.len(), run.ends_line));
            nodes[parent].1.push_child(id);
            nodes.push((id, semantic));
        });
        ids.truncate(ordinal);
        if let (Some(anchor), Some(focus)) = (anchor, focus) {
            nodes[parent]
                .1
                .set_text_selection(TextSelection { anchor, focus });
        }
    }
}

struct Run<'a> {
    start: usize,
    text: &'a str,
    lengths: Vec<u8>,
    word_starts: Vec<u8>,
    ends_line: bool,
}

fn for_each_run(text: &str, mut emit: impl FnMut(Run<'_>)) {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let mut words = line.unicode_word_indices().peekable();
        let mut start = 0;
        let mut lengths = Vec::new();
        let mut word_starts = Vec::new();
        let clusters = line.grapheme_indices(true).flat_map(|(index, cluster)| {
            // The schema encodes a character's byte length in one byte. Only
            // split an exceptionally long grapheme at valid UTF-8 boundaries.
            if let Ok(size) = u8::try_from(cluster.len()) {
                Chars::One(Some((index, size)))
            } else {
                Chars::Scalars(index, cluster.char_indices())
            }
        });
        for (index, size) in clusters {
            if lengths.len() == usize::from(u8::MAX) + 1 {
                emit(Run {
                    start: offset + start,
                    text: &line[start..index],
                    lengths: std::mem::take(&mut lengths),
                    word_starts: std::mem::take(&mut word_starts),
                    ends_line: false,
                });
                start = index;
            }
            while words.peek().is_some_and(|(at, _)| *at < index) {
                words.next();
            }
            if words.peek().is_some_and(|(at, _)| *at == index) {
                word_starts.push(lengths.len() as u8);
                words.next();
            }
            lengths.push(size);
        }
        emit(Run {
            start: offset + start,
            text: &line[start..],
            lengths,
            word_starts,
            ends_line: line.ends_with('\n'),
        });
        offset += line.len();
    }
    if text.is_empty() || text.ends_with('\n') {
        emit(Run {
            start: text.len(),
            text: "",
            lengths: Vec::new(),
            word_starts: Vec::new(),
            ends_line: true,
        });
    }
}

enum Chars<'a> {
    One(Option<(usize, u8)>),
    Scalars(usize, std::str::CharIndices<'a>),
}

impl Iterator for Chars<'_> {
    type Item = (usize, u8);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::One(value) => value.take(),
            Self::Scalars(base, chars) => chars
                .next()
                .map(|(i, scalar)| (*base + i, scalar.len_utf8() as u8)),
        }
    }
}

fn byte_to_character(lengths: &[u8], byte: usize) -> usize {
    let mut offset = 0;
    lengths
        .iter()
        .take_while(|&&length| {
            offset += usize::from(length);
            offset <= byte
        })
        .count()
}

pub(super) fn resolve(
    published: &HashMap<SemanticId, Node>,
    target: SemanticId,
    selection: TextSelection,
) -> Option<(usize, usize)> {
    let target = published.get(&target)?;
    let mut base = 0;
    let mut anchor = None;
    let mut focus = None;
    for child in target.children() {
        let run = published.get(child)?;
        if run.role() != Role::TextRun {
            continue;
        }
        for (position, offset) in [
            (selection.anchor, &mut anchor),
            (selection.focus, &mut focus),
        ] {
            if position.node == *child {
                let spans = run.character_lengths().get(..position.character_index)?;
                *offset = Some(
                    base + spans
                        .iter()
                        .map(|&length| usize::from(length))
                        .sum::<usize>(),
                );
            }
        }
        if let (Some(anchor), Some(focus)) = (anchor, focus) {
            return Some((anchor, focus));
        }
        base += run.value()?.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_selection_round_trips_unicode_across_lines() {
        let mut nodes = vec![(NodeId(5), Node::new(Role::MultilineTextInput))];
        let text = "a👩‍🔬\r\n文\n";
        Runs::default().append(
            &mut nodes,
            0,
            text,
            Some((text.len(), 1)),
            TextDirection::LeftToRight,
        );
        let nodes: HashMap<_, _> = nodes.into_iter().collect();
        let selection = nodes[&NodeId(5)].text_selection().unwrap();
        assert_eq!(
            resolve(&nodes, NodeId(5), *selection),
            Some((text.len(), 1))
        );
        assert_eq!(nodes[&selection.anchor.node].value(), Some(""));
        assert_eq!(
            nodes[&selection.focus.node].character_lengths(),
            &[1, 11, 2]
        );
    }
}
