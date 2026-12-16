//! Output sanitization helpers for external URLs and cached CSS colour tokens.

/// Accepts only well-formed `https://` URLs with a non-empty host and no control characters.
pub fn safe_https_url(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let rest = trimmed.strip_prefix("https://")?;
    if rest.is_empty()
        || rest
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\''))
    {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || !host.contains('.') {
        return None;
    }
    Some(trimmed)
}

/// Accepts only strict `#RRGGBB` 6-digit hex colours before interpolating into inline styles.
pub fn safe_hex_color(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#')?;
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(trimmed)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_or_non_https_urls() {
        assert_eq!(
            safe_https_url("https://www.imdb.com/title/tt11280740/"),
            Some("https://www.imdb.com/title/tt11280740/")
        );
        assert_eq!(safe_https_url("javascript:alert(1)"), None);
        assert_eq!(safe_https_url("data:text/html,<script>"), None);
        assert_eq!(safe_https_url("http://example.com"), None);
        assert_eq!(safe_https_url("https://"), None);
        assert_eq!(safe_https_url("https://foo.bar/a\"b"), None);
        assert_eq!(safe_https_url("https://localhost/test"), None);
    }

    #[test]
    fn validates_strict_six_digit_hex_colors() {
        assert_eq!(safe_hex_color(" #1D3A57 "), Some("#1D3A57"));
        assert_eq!(safe_hex_color("#ffb224"), Some("#ffb224"));
        assert_eq!(safe_hex_color("#1D3A57; background-image: url(x)"), None);
        assert_eq!(safe_hex_color("red"), None);
        assert_eq!(safe_hex_color("#123"), None);
    }
}
