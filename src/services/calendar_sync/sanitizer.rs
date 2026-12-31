pub(crate) const REDACTED_URL: &str = "***redacted-url***";

pub(crate) fn redact_url(url: &str) -> String {
    if let Some(index) = url.find("/calendar/ical/") {
        let prefix_end = index + "/calendar/ical/".len();
        let prefix = &url[..prefix_end];
        return format!("{}***redacted***", prefix);
    }

    REDACTED_URL.to_string()
}

pub(crate) fn sanitize_error_message(message: &str, source_url: &str) -> String {
    let mut sanitized = if source_url.is_empty() {
        message.to_string()
    } else {
        message.replace(source_url, REDACTED_URL)
    };

    sanitized = redact_embedded_urls(&sanitized);
    redact_bearer_tokens(&sanitized)
}

fn redact_embedded_urls(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut remaining = input;
    while let Some(start) = remaining.find("http") {
        out.push_str(&remaining[..start]);
        remaining = &remaining[start..];
        if remaining.starts_with("https://") || remaining.starts_with("http://") {
            let end = remaining
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ']' | '>'))
                .unwrap_or(remaining.len());
            out.push_str(&redact_url(&remaining[..end]));
            remaining = &remaining[end..];
        } else {
            out.push_str("http");
            remaining = &remaining[4..];
        }
    }
    out.push_str(remaining);
    out
}

fn redact_bearer_tokens(input: &str) -> String {
    let marker = "Bearer ";
    let lower = input.to_ascii_lowercase();
    let marker_lower = marker.to_ascii_lowercase();

    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;

    while let Some(rel_pos) = lower[cursor..].find(&marker_lower) {
        let marker_pos = cursor + rel_pos;
        out.push_str(&input[cursor..marker_pos]);
        out.push_str(marker);

        let token_start = marker_pos + marker.len();
        let token = input[token_start..].trim_start();
        let token_len = token
            .find(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | ')' | ']' | '>'))
            .unwrap_or(token.len());
        let token_end = input.len() - token.len() + token_len;

        out.push_str("***redacted***");
        cursor = token_end;
    }

    out.push_str(&input[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::{redact_url, sanitize_error_message, REDACTED_URL};

    #[test]
    fn preserves_non_ascii_diagnostics_while_hiding_private_values() {
        let text = "Réessayer 📆 https://example.com/privé　Bearer  sécret　終了";
        assert_eq!(
            sanitize_error_message(text, ""),
            "Réessayer 📆 ***redacted-url***　Bearer ***redacted***　終了"
        );
    }

    #[test]
    fn redact_url_google_ics() {
        let redacted = redact_url(
            "https://calendar.google.com/calendar/ical/debp200517%40gmail.com/private-token/basic.ics",
        );
        assert_eq!(
            redacted,
            "https://calendar.google.com/calendar/ical/***redacted***"
        );
    }

    #[test]
    fn redact_url_fallback() {
        let redacted = redact_url("https://example.com/calendar.ics");
        assert_eq!(redacted, REDACTED_URL);
    }

    #[test]
    fn sanitize_error_message_redacts_any_embedded_url() {
        let msg = "request failed: https://calendar.google.com/calendar/ical/u%40mail/private-token/basic.ics timed out";
        let sanitized = sanitize_error_message(msg, "");

        assert!(!sanitized.contains("private-token"));
        assert!(sanitized.contains("https://calendar.google.com/calendar/ical/***redacted***"));
    }

    #[test]
    fn sanitize_error_message_redacts_bearer_token() {
        let msg = "upstream auth rejected Authorization: Bearer abc123.def456";
        let sanitized = sanitize_error_message(msg, "");

        assert!(!sanitized.contains("abc123.def456"));
        assert!(sanitized.contains("Bearer ***redacted***"));
    }
}
