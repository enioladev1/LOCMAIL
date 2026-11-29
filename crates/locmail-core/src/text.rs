//! Cleaning of untrusted text taken from messages before it is stored, logged
//! or displayed.

/// Control characters and the Unicode bidirectional overrides that can make a
/// string display as something other than what it is.
pub(crate) fn is_unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{200E}'
                | '\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

/// Produces a single line: unsafe characters become spaces, runs of whitespace
/// collapse, and the result is at most `max_chars` long.
pub(crate) fn single_line(input: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(input.len().min(max_chars * 4));
    let mut count = 0;
    let mut pending_space = false;
    for c in input.chars() {
        if c.is_whitespace() || is_unsafe_char(c) {
            pending_space = !out.is_empty();
            continue;
        }
        let needed = if pending_space { 2 } else { 1 };
        if count + needed > max_chars {
            break;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(c);
        count += needed;
    }
    out
}

/// Truncates to at most `max_bytes` without splitting a character.
pub(crate) fn truncate_bytes(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    input.get(..end).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_line_strips_controls_and_bidi_overrides() {
        assert_eq!(
            single_line("  Hello\r\n\t\u{202E}World\0 ", 100),
            "Hello World"
        );
    }

    #[test]
    fn single_line_respects_the_character_limit() {
        assert_eq!(single_line("abc def", 5), "abc d");
        assert_eq!(single_line("abc def", 4), "abc");
        assert_eq!(single_line("ééééé", 3), "ééé");
    }

    #[test]
    fn truncate_bytes_keeps_character_boundaries() {
        assert_eq!(truncate_bytes("aé", 2), "a");
        assert_eq!(truncate_bytes("aé", 3), "aé");
    }
}
