//! Input formatters, Flutter's `services/text_formatter.dart`.

use std::fmt;
use std::sync::Arc;

use crate::editing::{TextEditingValue, TextRange, TextSelection, grapheme_count};

/// Rewrites an edit before it is applied, Flutter's `TextInputFormatter`.
///
/// `old_value` is the value before the edit and `new_value` the value the
/// edit would produce. The result is what the field shows.
pub trait TextInputFormatter {
    /// The value to use instead of `new_value`.
    fn format_edit_update(
        &self,
        old_value: &TextEditingValue,
        new_value: &TextEditingValue,
    ) -> TextEditingValue;
}

/// Runs `formatters` in order, each one getting the original `old_value`
/// and the previous formatter's result, as Flutter's `EditableText` does.
pub fn format_edit_update(
    formatters: &[&dyn TextInputFormatter],
    old_value: &TextEditingValue,
    new_value: &TextEditingValue,
) -> TextEditingValue {
    formatters.iter().fold(new_value.clone(), |value, formatter| {
        formatter.format_edit_update(old_value, &value)
    })
}

/// How [`LengthLimitingTextInputFormatter`] treats text past the limit,
/// Flutter's `MaxLengthEnforcement`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaxLengthEnforcement {
    /// No limit is applied.
    None,
    /// The text is cut to the limit, even while an input method composes.
    #[default]
    Enforced,
    /// Text composed by an input method may run past the limit until the
    /// composition ends, then it is cut.
    TruncateAfterCompositionEnds,
}

/// Limits the text to a number of grapheme clusters, Flutter's
/// `LengthLimitingTextInputFormatter`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LengthLimitingTextInputFormatter {
    /// The most grapheme clusters allowed. `None` means no limit.
    pub max_length: Option<usize>,
    /// What happens past the limit.
    pub enforcement: MaxLengthEnforcement,
}

impl LengthLimitingTextInputFormatter {
    /// A formatter allowing at most `max_length` grapheme clusters, with
    /// [`MaxLengthEnforcement::Enforced`].
    pub fn new(max_length: Option<usize>) -> Self {
        Self {
            max_length,
            enforcement: MaxLengthEnforcement::Enforced,
        }
    }

    /// Returns a copy with a different enforcement.
    pub fn with_enforcement(mut self, enforcement: MaxLengthEnforcement) -> Self {
        self.enforcement = enforcement;
        self
    }

    /// `value` cut to its first `max_length` grapheme clusters, with the
    /// selection pulled inside and the composing range cut or dropped, as
    /// Flutter's `truncate` does. The selection comes out normalized.
    pub fn truncate(value: &TextEditingValue, max_length: usize) -> TextEditingValue {
        let value = value.clone().clamped();
        let cut = crate::editing::nth_grapheme_offset(&value.text, max_length);
        let text = value.text[..cut].to_owned();
        let selection = TextSelection {
            base: value.selection.start().min(cut),
            extent: value.selection.end().min(cut),
            ..value.selection
        };
        let composing = value
            .composing
            .filter(|c| cut > c.start)
            .map(|c| TextRange::new(c.start, c.end.min(cut)));
        TextEditingValue {
            text,
            selection,
            composing: None,
        }
        .with_composing(composing)
    }
}

impl TextInputFormatter for LengthLimitingTextInputFormatter {
    fn format_edit_update(
        &self,
        old_value: &TextEditingValue,
        new_value: &TextEditingValue,
    ) -> TextEditingValue {
        let Some(max_length) = self.max_length else {
            return new_value.clone();
        };
        if grapheme_count(&new_value.text) <= max_length {
            return new_value.clone();
        }
        match self.enforcement {
            MaxLengthEnforcement::None => new_value.clone(),
            MaxLengthEnforcement::Enforced => {
                // Already full and typing more without a selection: keep
                // the old value.
                if grapheme_count(&old_value.text) == max_length && old_value.selection.is_collapsed() {
                    return old_value.clone();
                }
                Self::truncate(new_value, max_length)
            }
            MaxLengthEnforcement::TruncateAfterCompositionEnds => {
                if grapheme_count(&old_value.text) == max_length && old_value.composing.is_none() {
                    return old_value.clone();
                }
                if new_value.composing.is_some() {
                    return new_value.clone();
                }
                Self::truncate(new_value, max_length)
            }
        }
    }
}

/// Allows or denies characters, Flutter's `FilteringTextInputFormatter`
/// with a character predicate in place of a regular expression.
///
/// Denying replaces every matching character with the replacement string.
/// Allowing replaces every maximal run of characters that do not match
/// with one replacement string, which is what Flutter's allow mode does
/// with a single-character pattern. The selection and composing range
/// follow the edits the way [`TextEditingValue::replaced`] moves them.
#[derive(Clone)]
pub struct FilteringTextInputFormatter {
    predicate: Arc<dyn Fn(char) -> bool + Send + Sync>,
    allow: bool,
    replacement: String,
}

impl FilteringTextInputFormatter {
    /// Keeps only characters for which `predicate` is true.
    pub fn allow(predicate: impl Fn(char) -> bool + Send + Sync + 'static) -> Self {
        Self {
            predicate: Arc::new(predicate),
            allow: true,
            replacement: String::new(),
        }
    }

    /// Removes characters for which `predicate` is true.
    pub fn deny(predicate: impl Fn(char) -> bool + Send + Sync + 'static) -> Self {
        Self {
            predicate: Arc::new(predicate),
            allow: false,
            replacement: String::new(),
        }
    }

    /// Returns a copy that puts `replacement` where text was filtered out.
    pub fn with_replacement(mut self, replacement: impl Into<String>) -> Self {
        self.replacement = replacement.into();
        self
    }

    /// Allows ASCII digits only, Flutter's `FilteringTextInputFormatter.digitsOnly`.
    pub fn digits_only() -> Self {
        Self::allow(|c| c.is_ascii_digit())
    }

    /// Denies line feeds, Flutter's `FilteringTextInputFormatter.singleLineFormatter`.
    pub fn single_line() -> Self {
        Self::deny(|c| c == '\n')
    }

    /// Whether this formatter keeps matching characters (true) or removes
    /// them (false).
    pub fn is_allow(&self) -> bool {
        self.allow
    }

    /// The string put where text was filtered out.
    pub fn replacement(&self) -> &str {
        &self.replacement
    }

    /// The byte ranges of `text` to replace, in order and not touching.
    fn filtered_ranges(&self, text: &str) -> Vec<TextRange> {
        let mut ranges: Vec<TextRange> = Vec::new();
        for (index, c) in text.char_indices() {
            let matches = (self.predicate)(c);
            let end = index + c.len_utf8();
            if self.allow {
                if matches {
                    continue;
                }
                match ranges.last_mut() {
                    Some(last) if last.end == index => last.end = end,
                    _ => ranges.push(TextRange::new(index, end)),
                }
            } else if matches {
                ranges.push(TextRange::new(index, end));
            }
        }
        ranges
    }
}

impl fmt::Debug for FilteringTextInputFormatter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FilteringTextInputFormatter")
            .field("allow", &self.allow)
            .field("replacement", &self.replacement)
            .finish_non_exhaustive()
    }
}

impl TextInputFormatter for FilteringTextInputFormatter {
    fn format_edit_update(
        &self,
        _old_value: &TextEditingValue,
        new_value: &TextEditingValue,
    ) -> TextEditingValue {
        let value = new_value.clone().clamped();
        let ranges = self.filtered_ranges(&value.text);
        if ranges.is_empty() {
            return value;
        }
        let mut text = String::with_capacity(value.text.len());
        let mut last = 0;
        for range in &ranges {
            text.push_str(&value.text[last..range.start]);
            text.push_str(&self.replacement);
            last = range.end;
        }
        text.push_str(&value.text[last..]);
        let replacement_len = self.replacement.len();
        let adjust = |index: usize| -> usize {
            let mut result = index;
            for range in &ranges {
                if index >= range.end {
                    result = result + replacement_len - range.len();
                } else if index > range.start {
                    // Inside a filtered range: to the end of its replacement.
                    result = result - (index - range.start) + replacement_len;
                    break;
                } else {
                    break;
                }
            }
            result
        };
        let selection = TextSelection {
            base: adjust(value.selection.base),
            extent: adjust(value.selection.extent),
            ..value.selection
        };
        let composing = value
            .composing
            .map(|c| TextRange::new(adjust(c.start), adjust(c.end)));
        TextEditingValue {
            text,
            selection,
            composing: None,
        }
        .with_composing(composing)
        .clamped()
    }
}
