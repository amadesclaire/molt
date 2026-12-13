//! Tests of the editing model: ranges, selections, values, deltas,
//! boundaries, UTF-16 conversion, formatters and undo. No layout needed.

use std::time::Duration;

use super::*;

/// "a", a family ZWJ sequence (man, ZWJ, woman, ZWJ, girl), "b", a space,
/// "e" with two combining marks, "x". Grapheme boundaries: 0, 1, 19, 20,
/// 21, 26, 27.
const CLUSTERS: &str = "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b e\u{301}\u{302}x";
const CLUSTER_BOUNDARIES: [usize; 7] = [0, 1, 19, 20, 21, 26, 27];

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

// Offsets and boundaries.

#[test]
fn clamp_offset_handles_out_of_range_and_mid_code_point() {
    let text = "a\u{e9}b"; // e acute is 2 bytes: 1..3
    assert_eq!(clamp_offset(text, 0), 0);
    assert_eq!(clamp_offset(text, 2), 1);
    assert_eq!(clamp_offset(text, 3), 3);
    assert_eq!(clamp_offset(text, 99), 4);
    assert_eq!(clamp_offset("", 5), 0);
}

#[test]
fn grapheme_boundaries_skip_whole_clusters() {
    let mut forward = vec![0];
    let mut offset = 0;
    while offset < CLUSTERS.len() {
        offset = next_grapheme_boundary(CLUSTERS, offset);
        forward.push(offset);
    }
    assert_eq!(forward, CLUSTER_BOUNDARIES);
    let mut backward = vec![CLUSTERS.len()];
    let mut offset = CLUSTERS.len();
    while offset > 0 {
        offset = previous_grapheme_boundary(CLUSTERS, offset);
        backward.push(offset);
    }
    backward.reverse();
    assert_eq!(backward, CLUSTER_BOUNDARIES);
    for offset in 0..=CLUSTERS.len() + 2 {
        assert_eq!(
            is_grapheme_boundary(CLUSTERS, offset),
            CLUSTER_BOUNDARIES.contains(&offset),
            "{offset}"
        );
    }
    assert_eq!(grapheme_count(CLUSTERS), 6);
    assert_eq!(nth_grapheme_offset(CLUSTERS, 2), 19);
    assert_eq!(nth_grapheme_offset(CLUSTERS, 60), CLUSTERS.len());
}

#[test]
fn grapheme_boundaries_from_inside_a_cluster() {
    // 5 is a code point boundary inside the ZWJ sequence, 6 is inside the
    // ZWJ itself.
    for inside in [2, 5, 6, 9, 18] {
        assert_eq!(next_grapheme_boundary(CLUSTERS, inside), 19, "{inside}");
        assert_eq!(previous_grapheme_boundary(CLUSTERS, inside), 1, "{inside}");
        assert_eq!(floor_grapheme_boundary(CLUSTERS, inside), 1, "{inside}");
    }
    assert_eq!(next_grapheme_boundary(CLUSTERS, 999), CLUSTERS.len());
    assert_eq!(previous_grapheme_boundary(CLUSTERS, 999), 26);
    assert_eq!(next_grapheme_boundary("", 3), 0);
    assert_eq!(previous_grapheme_boundary("", 3), 0);
}

#[test]
fn word_segments_and_word_moves_with_punctuation() {
    let text = "Hello, world! It's 3.14 o'clock";
    assert_eq!(word_segment_at(text, 0), 0..5);
    assert_eq!(word_segment_at(text, 3), 0..5);
    assert_eq!(word_segment_at(text, 5), 5..6); // ","
    assert_eq!(word_segment_at(text, 6), 6..7); // " "
    assert_eq!(word_segment_at(text, 12), 12..13); // "!"
    assert_eq!(word_segment_at(text, 16), 14..18); // "It's"
    assert_eq!(word_segment_at(text, 21), 19..23); // "3.14"
    assert_eq!(word_segment_at(text, 24), 24..31); // "o'clock"
    assert_eq!(word_segment_at(text, text.len()), 24..31);
    assert_eq!(word_segment_at("", 0), 0..0);

    // Forward: to the end of the next word, punctuation being a word.
    let mut stops = Vec::new();
    let mut offset = 0;
    while offset < text.len() {
        offset = next_word_end(text, offset);
        stops.push(offset);
    }
    assert_eq!(stops, [5, 6, 12, 13, 18, 23, 31]);
    // Backward: to the start of the previous word.
    let mut stops = Vec::new();
    let mut offset = text.len();
    while offset > 0 {
        offset = previous_word_start(text, offset);
        stops.push(offset);
    }
    assert_eq!(stops, [24, 19, 14, 12, 7, 5, 0]);
    // From inside a word.
    assert_eq!(next_word_end(text, 2), 5);
    assert_eq!(previous_word_start(text, 9), 7);
    // Whitespace only.
    assert_eq!(next_word_end("   ", 0), 3);
    assert_eq!(previous_word_start("   ", 3), 0);
}

#[test]
fn hard_lines() {
    let text = "ab\ncd\n";
    assert_eq!(hard_line_start(text, 4), 3);
    assert_eq!(hard_line_end(text, 4), 5);
    assert_eq!(hard_line_start(text, 6), 6);
    assert_eq!(hard_line_end(text, 6), 6);
    assert_eq!(hard_line_end(text, 0), 2);
    assert_eq!(hard_line_start(text, 99), 6);
}

// UTF-16.

#[test]
fn utf16_conversion_with_surrogate_pairs() {
    // "a", U+1F600 (4 bytes, 2 UTF-16 units), "\u{e9}" (2 bytes, 1 unit), "b".
    let text = "a\u{1F600}\u{e9}b";
    let pairs = [(0, 0), (1, 1), (5, 3), (7, 4), (8, 5)];
    for (utf8, utf16) in pairs {
        assert_eq!(utf8_to_utf16_offset(text, utf8), utf16, "utf8 {utf8}");
        assert_eq!(utf16_to_utf8_offset(text, utf16), utf8, "utf16 {utf16}");
    }
    // Between the two halves of the surrogate pair: start of the character.
    assert_eq!(utf16_to_utf8_offset(text, 2), 1);
    // Past the end.
    assert_eq!(utf16_to_utf8_offset(text, 50), text.len());
    assert_eq!(utf8_to_utf16_offset(text, 50), 5);
    // Inside a code point clamps down first.
    assert_eq!(utf8_to_utf16_offset(text, 3), 1);
    assert_eq!(utf8_to_utf16_offset(text, 6), 3);

    let selection = TextSelection::new(7, 1).with_affinity(TextAffinity::Upstream);
    let utf16 = selection.to_utf16(text);
    assert_eq!((utf16.base, utf16.extent), (4, 1));
    assert_eq!(utf16.affinity, TextAffinity::Upstream);
    assert_eq!(utf16.from_utf16(text), selection);
    let range = TextRange::new(1, 5);
    assert_eq!(range.to_utf16(text), TextRange::new(1, 3));
    assert_eq!(TextRange::new(1, 3).from_utf16(text), range);
}

// TextRange and TextSelection.

#[test]
fn text_range_accessors() {
    let text = "hello world";
    let r = TextRange::new(8, 6);
    assert!(!r.is_normalized());
    assert_eq!(r.normalized(), TextRange::new(6, 8));
    assert_eq!(r.len(), 2);
    assert_eq!(r.to_range(), 6..8);
    assert!(r.contains(7) && r.contains(8) && !r.contains(9));
    assert_eq!(r.text_before(text), "hello ");
    assert_eq!(r.text_inside(text), "wo");
    assert_eq!(r.text_after(text), "rld");
    assert!(TextRange::collapsed(3).is_collapsed());
    assert_eq!(TextRange::from(2..4), TextRange::new(2, 4));
    // Out of range and mid code point.
    let text = "a\u{e9}";
    let bad = TextRange::new(2, 50);
    assert!(!bad.is_valid_for(text));
    assert_eq!(bad.clamped(text), TextRange::new(1, 3));
    assert_eq!(bad.text_inside(text), "\u{e9}");
    assert_eq!(bad.text_after(text), "");
}

#[test]
fn selection_positions_follow_flutter() {
    let forward = TextSelection::new(2, 5);
    assert_eq!((forward.start(), forward.end()), (2, 5));
    assert_eq!(forward.base_position(), TextPosition::new(2));
    assert_eq!(forward.extent_position(), TextPosition::upstream(5));
    let backward = TextSelection::new(5, 2);
    assert!(!backward.is_normalized());
    assert_eq!(backward.base_position(), TextPosition::upstream(5));
    assert_eq!(backward.extent_position(), TextPosition::new(2));
    assert_eq!(backward.range(), TextRange::new(2, 5));
    let caret = TextSelection::collapsed(3).with_affinity(TextAffinity::Upstream);
    assert_eq!(caret.extent_position(), TextPosition::upstream(3));
    assert_eq!(
        TextSelection::from_position(TextPosition::upstream(4)),
        TextSelection::collapsed(4).with_affinity(TextAffinity::Upstream)
    );
}

#[test]
fn selection_extend_and_expand() {
    let s = TextSelection::new(2, 5);
    assert_eq!(s.extend_to(TextPosition::new(1)), TextSelection::new(2, 1));
    // Inside: unchanged.
    assert_eq!(s.expand_to(TextPosition::new(3), false), s);
    // Before: base becomes the end.
    assert_eq!(s.expand_to(TextPosition::new(0), false), TextSelection::new(5, 0));
    // After a normalized selection: base stays.
    assert_eq!(s.expand_to(TextPosition::new(9), false), TextSelection::new(2, 9));
    // Reversed selection, after: base becomes the start.
    assert_eq!(
        TextSelection::new(5, 2).expand_to(TextPosition::new(9), false),
        TextSelection::new(2, 9)
    );
    // Extent at index takes the position's affinity.
    assert_eq!(
        s.expand_to(TextPosition::upstream(0), true),
        TextSelection::new(5, 0).with_affinity(TextAffinity::Upstream)
    );
    assert_eq!(
        TextSelection::new(5, 2).expand_to(TextPosition::new(0), false),
        TextSelection::new(5, 0)
    );
}

// TextEditingValue.

#[test]
fn value_new_and_validity() {
    let v = TextEditingValue::new("abc");
    assert_eq!(v.selection, TextSelection::collapsed(3));
    assert!(v.is_valid());
    let bad = TextEditingValue {
        text: "a\u{e9}".into(),
        selection: TextSelection::new(2, 99),
        composing: Some(TextRange::new(3, 0)),
    };
    assert!(!bad.is_valid());
    let fixed = bad.clamped();
    assert!(fixed.is_valid());
    assert_eq!(fixed.selection, TextSelection::new(1, 3));
    assert_eq!(fixed.composing, Some(TextRange::new(0, 3)));
    // An empty composing range means not composing.
    let v = TextEditingValue::new("abc").with_composing(Some(TextRange::collapsed(1)));
    assert_eq!(v.composing, None);
    assert!(!v.is_composing());
    let v = TextEditingValue::new("abc").with_composing(Some(TextRange::new(1, 3)));
    assert_eq!(v.composing_text(), Some("bc"));
    let v = v.with_selection(TextSelection::new(0, 2));
    assert_eq!(v.selected_text(), "ab");
}

#[test]
fn replaced_moves_selection_and_composing_like_flutter() {
    let v = TextEditingValue {
        text: "hello world".into(),
        selection: TextSelection::new(1, 9),
        composing: Some(TextRange::new(6, 11)),
    };
    // Replace "lo w" (3..7) with "LOW!!".
    let r = v.replaced(TextRange::new(3, 7), "LOW!!");
    assert_eq!(r.text, "helLOW!!orld");
    // 1 is before the range: stays. 9 is after: shifts by +1.
    assert_eq!(r.selection, TextSelection::new(1, 10));
    // 6 is inside the range: goes to the end of the replacement (3 + 5).
    assert_eq!(r.composing, Some(TextRange::new(8, 12)));

    // A caret at the insertion point goes after the inserted text.
    let v = TextEditingValue::new("ac").with_selection(TextSelection::collapsed(1));
    let r = v.replaced(TextRange::collapsed(1), "b");
    assert_eq!(r.text, "abc");
    assert_eq!(r.selection, TextSelection::collapsed(2));

    // A composing range that collapses is dropped.
    let v = TextEditingValue::new("abcd").with_composing(Some(TextRange::new(1, 3)));
    let r = v.replaced(TextRange::new(0, 4), "");
    assert_eq!(r.text, "");
    assert_eq!(r.composing, None);
    assert_eq!(r.selection, TextSelection::collapsed(0));

    // Bad ranges are clamped, never panic.
    let v = TextEditingValue::new("a\u{e9}");
    let r = v.replaced(TextRange::new(50, 2), "x");
    assert_eq!(r.text, "ax");
    assert!(r.is_valid());
}

// Deltas.

#[test]
fn deltas_apply() {
    let value = TextEditingValue::new("hello");
    let insertion = TextEditingDelta::Insertion {
        old_text: "hello".into(),
        inserted: " world".into(),
        offset: 5,
        selection: TextSelection::collapsed(11),
        composing: None,
    };
    let v = insertion.apply(&value);
    assert_eq!(v.text, "hello world");
    assert_eq!(v.selection, TextSelection::collapsed(11));

    let deletion = TextEditingDelta::Deletion {
        old_text: v.text.clone(),
        deleted_range: TextRange::new(0, 6),
        selection: TextSelection::collapsed(0),
        composing: None,
    };
    let v = deletion.apply(&v);
    assert_eq!(v.text, "world");

    let replacement = TextEditingDelta::Replacement {
        old_text: v.text.clone(),
        replacement: "\u{4f60}\u{597d}".into(),
        replaced_range: TextRange::new(0, 5),
        selection: TextSelection::collapsed(6),
        composing: Some(TextRange::new(0, 6)),
    };
    let v = replacement.apply(&v);
    assert_eq!(v.text, "\u{4f60}\u{597d}");
    assert_eq!(v.composing, Some(TextRange::new(0, 6)));
    assert_eq!(replacement.old_text(), "world");

    let non_text = TextEditingDelta::NonTextUpdate {
        old_text: v.text.clone(),
        selection: TextSelection::new(0, 3),
        composing: None,
    };
    let v = non_text.apply(&v);
    assert_eq!(v.text, "\u{4f60}\u{597d}");
    assert_eq!(v.selection, TextSelection::new(0, 3));
    assert_eq!(v.composing, None);
}

#[test]
fn deltas_with_stale_offsets_are_clamped() {
    let value = TextEditingValue::new("a\u{e9}");
    let delta = TextEditingDelta::Insertion {
        old_text: "something else".into(),
        inserted: "Z".into(),
        offset: 2, // inside the e acute
        selection: TextSelection::collapsed(400),
        composing: Some(TextRange::new(3, 99)),
    };
    let v = delta.apply(&value);
    assert_eq!(v.text, "aZ\u{e9}");
    assert!(v.is_valid());
    assert_eq!(v.selection, TextSelection::collapsed(4));
    // 3 is inside the e acute (2..4): clamped back to 2.
    assert_eq!(v.composing, Some(TextRange::new(2, 4)));
    let delta = TextEditingDelta::Deletion {
        old_text: String::new(),
        deleted_range: TextRange::new(90, 1),
        selection: TextSelection::collapsed(1),
        composing: None,
    };
    assert_eq!(delta.apply(&value).text, "a");
}

#[test]
fn delta_between_finds_the_edit() {
    let old = TextEditingValue::new("hello world");
    let cases = [
        ("hello brave world", "Insertion"),
        ("hello", "Deletion"),
        ("hello there", "Replacement"),
        ("hello world", "NonTextUpdate"),
    ];
    for (text, kind) in cases {
        let new = TextEditingValue::new(text);
        let delta = TextEditingDelta::between(&old, &new);
        let name = match &delta {
            TextEditingDelta::Insertion { .. } => "Insertion",
            TextEditingDelta::Deletion { .. } => "Deletion",
            TextEditingDelta::Replacement { .. } => "Replacement",
            TextEditingDelta::NonTextUpdate { .. } => "NonTextUpdate",
        };
        assert_eq!(name, kind, "{text}");
        assert_eq!(delta.apply(&old), new, "{text}");
    }
    let delta = TextEditingDelta::between(&old, &TextEditingValue::new("hello brave world"));
    assert!(matches!(
        delta,
        TextEditingDelta::Insertion { ref inserted, offset: 6, .. } if inserted == "brave "
    ));
    // Multi-byte characters stay whole.
    let old = TextEditingValue::new("\u{e9}\u{e8}");
    let new = TextEditingValue::new("\u{e9}\u{ea}");
    let delta = TextEditingDelta::between(&old, &new);
    assert!(matches!(
        delta,
        TextEditingDelta::Replacement { replaced_range, .. } if replaced_range == TextRange::new(2, 4)
    ));
    assert_eq!(delta.apply(&old), new);
}

// Formatters.

fn typed(old: &str, new: &str) -> (TextEditingValue, TextEditingValue) {
    (TextEditingValue::new(old), TextEditingValue::new(new))
}

#[test]
fn length_limit_counts_grapheme_clusters() {
    let limit = LengthLimitingTextInputFormatter::new(Some(3));
    // Three clusters, 20 bytes: allowed.
    let (old, new) = typed("a", "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b");
    assert_eq!(limit.format_edit_update(&old, &new), new);
    // Pasting past the limit truncates at a cluster boundary.
    let (old, new) = typed("", "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}bcd");
    let out = limit.format_edit_update(&old, &new);
    assert_eq!(out.text, "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b");
    assert_eq!(out.selection, TextSelection::collapsed(20));
    // Already full with a caret: the old value wins.
    let (old, new) = typed("abc", "abcd");
    assert_eq!(limit.format_edit_update(&old, &new), old);
    // Full but with a selection being replaced: truncate.
    let old = TextEditingValue::new("abc").with_selection(TextSelection::new(0, 1));
    let new = TextEditingValue::new("xyzbc").with_selection(TextSelection::collapsed(3));
    let out = limit.format_edit_update(&old, &new);
    assert_eq!(out.text, "xyz");
    assert_eq!(out.selection, TextSelection::collapsed(3));
    // No limit.
    let none = LengthLimitingTextInputFormatter::new(None);
    let (old, new) = typed("", "abcdef");
    assert_eq!(none.format_edit_update(&old, &new), new);
    let off = LengthLimitingTextInputFormatter::new(Some(1)).with_enforcement(MaxLengthEnforcement::None);
    assert_eq!(off.format_edit_update(&old, &new), new);
}

#[test]
fn length_limit_truncates_selection_and_composing() {
    let value = TextEditingValue {
        text: "abcdef".into(),
        selection: TextSelection::new(5, 2),
        composing: Some(TextRange::new(1, 6)),
    };
    let out = LengthLimitingTextInputFormatter::truncate(&value, 3);
    assert_eq!(out.text, "abc");
    assert_eq!(out.selection, TextSelection::new(2, 3));
    assert_eq!(out.composing, Some(TextRange::new(1, 3)));
    let out = LengthLimitingTextInputFormatter::truncate(&value, 1);
    assert_eq!(out.composing, None);
}

#[test]
fn length_limit_after_composition_ends() {
    let limit = LengthLimitingTextInputFormatter::new(Some(2))
        .with_enforcement(MaxLengthEnforcement::TruncateAfterCompositionEnds);
    // Composing: allowed past the limit.
    let old = TextEditingValue::new("ab").with_composing(Some(TextRange::new(0, 2)));
    let new = TextEditingValue::new("abc").with_composing(Some(TextRange::new(0, 3)));
    assert_eq!(limit.format_edit_update(&old, &new), new);
    // Composition ended: truncated.
    let ended = TextEditingValue::new("abc");
    assert_eq!(limit.format_edit_update(&new, &ended).text, "ab");
    // Full and not composing: old value.
    let (old, new) = typed("ab", "abc");
    assert_eq!(limit.format_edit_update(&old, &new), old);
}

#[test]
fn filtering_allow_and_deny() {
    let digits = FilteringTextInputFormatter::digits_only();
    assert!(digits.is_allow());
    let new = TextEditingValue {
        text: "a1b22c".into(),
        selection: TextSelection::new(2, 6),
        composing: None,
    };
    let out = digits.format_edit_update(&TextEditingValue::default(), &new);
    assert_eq!(out.text, "122");
    // 2 is after "a" (removed) and "1": 1. 6 is the end: 3.
    assert_eq!(out.selection, TextSelection::new(1, 3));

    // Allow replaces each run of rejected characters once.
    let dashes = FilteringTextInputFormatter::digits_only().with_replacement("-");
    let out = dashes.format_edit_update(&TextEditingValue::default(), &TextEditingValue::new("1ab2c"));
    assert_eq!(out.text, "1-2-");
    assert_eq!(out.selection, TextSelection::collapsed(4));

    // Deny replaces each matching character.
    let vowels = FilteringTextInputFormatter::deny(|c| "aeiou".contains(c)).with_replacement("*");
    assert_eq!(vowels.replacement(), "*");
    let new = TextEditingValue::new("beautiful").with_selection(TextSelection::collapsed(3));
    let out = vowels.format_edit_update(&TextEditingValue::default(), &new);
    assert_eq!(out.text, "b***t*f*l");
    assert_eq!(out.selection, TextSelection::collapsed(3));

    // A caret inside a removed run goes to the end of its replacement.
    let strip = FilteringTextInputFormatter::deny(|c| c == 'x');
    let new = TextEditingValue {
        text: "axxb".into(),
        selection: TextSelection::collapsed(2),
        composing: Some(TextRange::new(1, 4)),
    };
    let out = strip.format_edit_update(&TextEditingValue::default(), &new);
    assert_eq!(out.text, "ab");
    assert_eq!(out.selection, TextSelection::collapsed(1));
    assert_eq!(out.composing, Some(TextRange::new(1, 2)));

    let single = FilteringTextInputFormatter::single_line();
    let out = single.format_edit_update(&TextEditingValue::default(), &TextEditingValue::new("a\nb\n"));
    assert_eq!(out.text, "ab");
    assert!(format!("{single:?}").contains("FilteringTextInputFormatter"));
}

#[test]
fn formatters_chain_in_order() {
    let digits = FilteringTextInputFormatter::digits_only();
    let limit = LengthLimitingTextInputFormatter::new(Some(3));
    let old = TextEditingValue::new("1");
    let new = TextEditingValue::new("1a2b3c4");
    let out = format_edit_update(&[&digits, &limit], &old, &new);
    assert_eq!(out.text, "123");
    let out = format_edit_update(&[], &old, &new);
    assert_eq!(out, new);
}

// Undo.

fn v(text: &str) -> TextEditingValue {
    TextEditingValue::new(text)
}

#[test]
fn undo_coalesces_typing_within_the_throttle() {
    let mut h = UndoHistory::new();
    assert!(h.is_empty());
    h.record(&v(""), ms(0));
    assert_eq!(h.len(), 1);
    // A burst of typing.
    h.record(&v("a"), ms(1000));
    h.record(&v("ab"), ms(1100));
    h.record(&v("abc"), ms(1200));
    // The throttle ran out: "abc" is one step.
    h.record(&v("abcd"), ms(2000));
    assert_eq!(h.len(), 2);
    assert!(h.can_undo());
    // Undo while "abcd" waits: drops it and shows the newest step.
    assert_eq!(h.undo(ms(2100)), Some(v("abc")));
    assert_eq!(h.undo(ms(2200)), Some(v("")));
    assert_eq!(h.undo(ms(2300)), None);
    assert!(h.can_redo());
    assert_eq!(h.redo(ms(2400)), Some(v("abc")));
    assert_eq!(h.redo(ms(2500)), None);
    // Recording what undo returned is not a new step.
    h.record(&v("abc"), ms(2600));
    assert!(h.can_undo());
    assert_eq!(h.undo(ms(2700)), Some(v("")));
}

#[test]
fn undo_new_edit_drops_redo_and_flush_pushes() {
    let mut h = UndoHistory::new();
    h.record(&v(""), ms(0));
    h.record(&v("one"), ms(10));
    h.flush(ms(600));
    assert_eq!(h.len(), 2);
    assert_eq!(h.undo(ms(700)), Some(v("")));
    h.record(&v("two"), ms(800));
    // Redo is gone once a new change waits or lands.
    assert!(!h.can_redo());
    assert_eq!(h.redo(ms(900)), None);
    h.flush(ms(1400));
    assert_eq!(h.len(), 2);
    assert_eq!(h.undo(ms(1500)), Some(v("")));
    assert_eq!(h.redo(ms(1600)), Some(v("two")));
    h.clear();
    assert!(h.is_empty());
    assert_eq!(h.undo(ms(0)), None);
}

#[test]
fn undo_skips_selection_moves_and_composing() {
    let mut h = UndoHistory::with_throttle(Duration::ZERO);
    h.record(&v("ab"), ms(0));
    // Selection only: not a step.
    h.record(&v("ab").with_selection(TextSelection::collapsed(0)), ms(1));
    // Composing: not recorded.
    let composing = v("abc").with_composing(Some(TextRange::new(2, 3)));
    h.record(&composing, ms(2));
    h.record(&v("abc"), ms(3));
    h.flush(ms(4));
    assert_eq!(h.len(), 2);
    assert_eq!(h.undo(ms(5)), Some(v("ab")));
    // With composing allowed (Android), composing values are steps.
    let mut h = UndoHistory::with_throttle(Duration::ZERO);
    h.ignore_composing = false;
    h.record(&v("ab"), ms(0));
    h.record(&composing, ms(1));
    h.flush(ms(1));
    assert_eq!(h.len(), 2);
}
