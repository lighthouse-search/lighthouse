// Shortens a string to at most `max_len` characters. Counts characters rather than bytes: String::truncate panics if
// the cut lands inside a multi-byte character, which non-English search results hit.
pub fn crop_string(s: Option<String>, max_len: usize) -> Option<String> {
    let s = s?;
    match s.char_indices().nth(max_len) {
        Some((index, _)) => Some(s[..index].to_string()),
        None => Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_on_character_boundaries() {
        assert_eq!(crop_string(Some("hello".to_string()), 3), Some("hel".to_string()));
        assert_eq!(crop_string(Some("hi".to_string()), 3), Some("hi".to_string()));
        assert_eq!(crop_string(Some("ngā mihi".to_string()), 3), Some("ngā".to_string()));
        assert_eq!(crop_string(None, 3), None);
    }
}
