//! The engine's own cut of a text it quotes in a reason or a history line: a call's stderr,
//! an `is_error` result, a Worker's last line.

/// The longest piece of a text a reason quotes.
const MAX_QUOTE_CHARS: usize = 300;

/// `text`, cut to [`MAX_QUOTE_CHARS`] characters, an ellipsis marking the cut.
#[must_use]
pub(crate) fn quote(text: &str) -> String {
    match text.char_indices().nth(MAX_QUOTE_CHARS) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::quote;

    #[test]
    fn a_long_quote_is_cut() {
        let long = "é".repeat(400);
        let cut = quote(&long);
        assert_eq!(cut.chars().count(), 301);
        assert!(cut.ends_with('…'));
        assert_eq!(quote("short"), "short");
    }
}
