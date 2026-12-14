use super::{Execution, Value, error_nil, ok, pair, size};
use anyhow::{Context, Result};
use gleam_ui_bytecode::Native;
use unicode_segmentation::UnicodeSegmentation;

impl Execution {
    pub(super) fn native_text<'a>(
        &mut self,
        op: Native,
        get: impl Fn(usize) -> &'a Value,
    ) -> Result<Value> {
        use Native::*;
        let first = get(0);
        if matches!(op, StringConcat) {
            let mut len = 0;
            for value in first.list_iter()? {
                let value = value.text()?;
                self.spend(1)?;
                self.spend(value.len())?;
                len += value.len();
            }
            let mut output = String::with_capacity(len);
            for value in first.list_iter()? {
                output.push_str(value.text()?);
            }
            return Ok(Value::string(output));
        }
        if matches!(op, StringFromCodepoints) {
            let mut output = String::new();
            for value in first.list_iter()? {
                let codepoint = u32::try_from(value.int()?)
                    .ok()
                    .and_then(char::from_u32)
                    .context("invalid Unicode codepoint")?;
                self.spend(codepoint.len_utf8())?;
                output.push(codepoint);
            }
            return Ok(Value::string(output));
        }
        let input = first.text()?;
        let text = |n| get(n).text();
        let int = |n| get(n).int();
        if !matches!(op, StringByteSize | StringByteSlice | StringAppend) {
            self.spend(input.len())?;
        }
        match op {
            StringLength => size(input.graphemes(true).count()),
            StringByteSize => size(input.len()),
            StringAppend => {
                let suffix = text(1)?;
                if suffix.is_empty() {
                    return Ok(first.clone());
                }
                if input.is_empty() {
                    return Ok(get(1).clone());
                }
                let len = input.len().saturating_add(suffix.len());
                self.spend(len)?;
                let mut output = String::with_capacity(len);
                output.push_str(input);
                output.push_str(suffix);
                Ok(Value::string(output))
            }
            StringLowercase | StringUppercase => {
                let result = if matches!(op, StringLowercase) {
                    input.to_lowercase()
                } else {
                    input.to_uppercase()
                };
                self.spend(result.len())?;
                Ok(Value::string(result))
            }
            StringLess => {
                let other = text(1)?;
                self.spend(input.len().min(other.len()))?;
                Ok(Value::Bool(input < other))
            }
            StringGraphemeSlice => {
                let start = usize::try_from(int(1)?).context("invalid grapheme start")?;
                let count = usize::try_from(int(2)?).context("invalid grapheme length")?;
                let mut graphemes = input.grapheme_indices(true);
                let Some((offset, _)) = graphemes.nth(start) else {
                    return self.copy_text("");
                };
                let end = if count == 0 {
                    offset
                } else {
                    graphemes
                        .nth(count - 1)
                        .map_or(input.len(), |(offset, _)| offset)
                };
                self.text_part(first, &input[offset..end])
            }
            StringByteSlice => {
                let start = usize::try_from(int(1)?).context("invalid string byte offset")?;
                let len = usize::try_from(int(2)?).context("invalid string byte length")?;
                let end = start
                    .checked_add(len)
                    .context("invalid string byte length")?;
                self.text_part(
                    first,
                    input
                        .get(start..end)
                        .context("invalid string byte boundary")?,
                )
            }
            StringCrop | StringContains | StringStartsWith | StringEndsWith
            | StringRemovePrefix | StringRemoveSuffix => {
                let other = text(1)?;
                self.spend(other.len())?;
                match op {
                    StringCrop => {
                        self.text_part(first, input.find(other).map_or(input, |i| &input[i..]))
                    }
                    StringContains => Ok(Value::Bool(input.contains(other))),
                    StringStartsWith => Ok(Value::Bool(input.starts_with(other))),
                    StringEndsWith => Ok(Value::Bool(input.ends_with(other))),
                    StringRemovePrefix => {
                        self.text_part(first, input.strip_prefix(other).unwrap_or(input))
                    }
                    StringRemoveSuffix => {
                        self.text_part(first, input.strip_suffix(other).unwrap_or(input))
                    }
                    _ => unreachable!(),
                }
            }
            StringSplit | StringSplitOnce => {
                let pattern = text(1)?;
                self.spend(pattern.len())?;
                // The public gleam/string.split body handles the empty delimiter
                // using graphemes; Erlang's lower-level split finds no separator.
                if pattern.is_empty() {
                    return Value::sequence(vec![first.clone()]);
                }
                let mut parts = Vec::new();
                let limit = if matches!(op, StringSplitOnce) {
                    2
                } else {
                    usize::MAX
                };
                for part in input.splitn(limit, pattern) {
                    self.spend(1)?;
                    parts.push(self.text_part(first, part)?);
                }
                Value::sequence(parts)
            }
            StringReplace => {
                let pattern = text(1)?;
                let replacement = text(2)?;
                if input.is_empty() || pattern.is_empty() {
                    return Ok(first.clone());
                }
                self.spend(pattern.len().saturating_add(replacement.len()))?;
                if pattern == replacement {
                    return Ok(first.clone());
                }
                let matches = input.matches(pattern).count();
                if matches == 0 {
                    return Ok(first.clone());
                }
                let size = (input.len() - matches * pattern.len())
                    .saturating_add(matches.saturating_mul(replacement.len()));
                self.spend(size)?;
                let mut output = String::with_capacity(size);
                let mut parts = input.split(pattern);
                output.push_str(parts.next().unwrap_or_default());
                for part in parts {
                    output.push_str(replacement);
                    output.push_str(part);
                }
                Ok(Value::string(output))
            }
            StringTrim => {
                let leading = get(1).tag()? == 0;
                let is_space = |ch| {
                    matches!(
                        ch,
                        '\u{0009}'
                            ..='\u{000D}'
                                | ' '
                                | '\u{0085}'
                                | '\u{200E}'
                                | '\u{200F}'
                                | '\u{2028}'
                                | '\u{2029}'
                    )
                };
                self.text_part(
                    first,
                    if leading {
                        input.trim_start_matches(is_space)
                    } else {
                        input.trim_end_matches(is_space)
                    },
                )
            }
            StringPopGrapheme => match input.graphemes(true).next() {
                Some(head) => ok(pair(
                    self.text_part(first, head)?,
                    self.copy_text(&input[head.len()..])?,
                )?),
                None => error_nil(),
            },
            StringToGraphemes => {
                let mut items = Vec::new();
                for item in input.graphemes(true) {
                    self.spend(1)?;
                    items.push(self.text_part(first, item)?);
                }
                Value::sequence(items)
            }
            _ => unreachable!("not a text instruction"),
        }
    }
}
