// Shortens a string to at most `max_len` characters. Counts characters rather than bytes: String::truncate panics if
// the cut lands inside a multi-byte character, which non-English search results hit.
pub fn crop_string(s: Option<String>, max_len: usize) -> Option<String> {
    let s = s?;
    match s.char_indices().nth(max_len) {
        Some((index, _)) => Some(s[..index].to_string()),
        None => Some(s)
    }
}

// OpenSearch marks highlighted words with these (pre_tags/post_tags in endpoints/native_api/query.rs) rather than
// <em>: they're private-use characters, so they can't be confused with page text, which might contain a literal
// "<em>". Results carry plain text and highlight ranges, never HTML, so nothing from a crawled page is rendered as
// markup.
pub const HIGHLIGHT_START: char = '\u{E000}';
pub const HIGHLIGHT_END: char = '\u{E001}';

/// Splits an OpenSearch highlight fragment into plain text, cropped to `max_len` characters, and its highlighted
/// ranges as [start, end) offsets in UTF-16 code units (how JavaScript indexes strings). A highlight the crop cuts
/// through ends where the text does.
pub fn highlighted_text(fragment: &str, max_len: usize) -> (String, Vec<[usize; 2]>) {
    let mut text = String::new();
    let mut highlights: Vec<[usize; 2]> = Vec::new();
    let (mut chars, mut utf16) = (0, 0);
    let mut open: Option<usize> = None;
    for c in fragment.chars() {
        match c {
            HIGHLIGHT_START => open = open.or(Some(utf16)),
            HIGHLIGHT_END => {
                if let Some(start) = open.take() {
                    if utf16 > start {
                        highlights.push([start, utf16]);
                    }
                }
            }
            _ if chars == max_len => break,
            _ => {
                text.push(c);
                chars += 1;
                utf16 += c.len_utf16();
            }
        }
    }
    if let Some(start) = open {
        if utf16 > start {
            highlights.push([start, utf16]);
        }
    }
    (text, highlights)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_highlights_from_text() {
        let fragment = "officer \u{E000}Special\u{E001} police, \u{E000}Special\u{E001} (film)";
        let (text, highlights) = highlighted_text(fragment, 100);
        assert_eq!(text, "officer Special police, Special (film)");
        assert_eq!(highlights, vec![[8, 15], [24, 31]]);
        assert_eq!(&text[8..15], "Special");
    }

    #[test]
    fn crops_through_a_highlight_without_breaking_it() {
        let (text, highlights) = highlighted_text("2022 \u{E000}Special\u{E001} more", 7);
        assert_eq!(text, "2022 Sp");
        assert_eq!(highlights, vec![[5, 7]]);
    }

    #[test]
    fn counts_offsets_in_utf16() {
        // "😀" is two UTF-16 code units, "ā" one.
        let (text, highlights) = highlighted_text("😀 ā \u{E000}mihi\u{E001}", 100);
        assert_eq!(text, "😀 ā mihi");
        assert_eq!(highlights, vec![[5, 9]]);
    }

    #[test]
    fn crops_on_character_boundaries() {
        assert_eq!(crop_string(Some("hello".to_string()), 3), Some("hel".to_string()));
        assert_eq!(crop_string(Some("hi".to_string()), 3), Some("hi".to_string()));
        assert_eq!(crop_string(Some("ngā mihi".to_string()), 3), Some("ngā".to_string()));
        assert_eq!(crop_string(None, 3), None);
    }
}
