//! What happens to the text of Quill before somebody sees it.

/// Control characters are commands for a terminal, and some invisible ones change the order of the shown text.
pub fn without_control(text: &str) -> String {
    let hidden = |c: &char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    text.chars().filter(|c| !hidden(c)).map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// One line: the text must never press Enter in a terminal.
pub fn one_line(text: &str) -> String {
    without_control(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Quill likes to close an unfinished sentence with a full stop. It stays hidden while it can still go away.
pub fn open_words(open: &str) -> &str {
    open.trim_end().trim_end_matches(['.', '…'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_text_is_one_line() {
        assert_eq!(one_line("  Erste Zeile.\r\nrm -rf\t\u{1b}[A \u{7}ende\n"), "Erste Zeile. rm -rf [A ende");
        assert_eq!(one_line("\n"), "");
        assert_eq!(one_line("a\u{202e}b\u{2028}c\u{85}d"), "abc d");
    }

    #[test]
    fn open_full_stop_waits() {
        assert_eq!(open_words(" Der Zug. "), " Der Zug");
        assert_eq!(open_words(" Version 1.2..."), " Version 1.2");
        assert_eq!(open_words(" Wirklich?"), " Wirklich?");
    }
}
