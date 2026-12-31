#![allow(dead_code)]

use anyhow::{anyhow, Context, Result};
use reqwest::blocking::Client;
use reqwest::StatusCode;
use std::io::Read;
use std::thread;
use std::time::Duration;

use super::sanitizer;

pub struct IcsFetcher {
    client: Client,
    max_response_bytes: usize,
    max_retries: usize,
    retry_delay_ms: u64,
}

impl IcsFetcher {
    pub fn new() -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .https_only(true)
            .referer(false)
            .build()
            .context("Failed to build ICS fetch HTTP client")?;

        Ok(Self {
            client,
            max_response_bytes: 5 * 1024 * 1024,
            max_retries: 2,
            retry_delay_ms: 400,
        })
    }

    pub fn fetch_ics(&self, url: &str) -> Result<String> {
        if !url.starts_with("https://") {
            return Err(anyhow!("ICS URL must use HTTPS"));
        }

        let redacted = Self::redact_url(url);
        let mut last_error: Option<anyhow::Error> = None;

        for attempt in 0..=self.max_retries {
            match self.fetch_once(url) {
                Ok(content) => return Ok(content),
                Err(err) => {
                    let is_last_attempt = attempt == self.max_retries;
                    let sanitized_error = sanitizer::sanitize_error_message(&err.to_string(), url);
                    if is_last_attempt {
                        last_error = Some(anyhow!(sanitized_error).context(format!(
                            "Failed to fetch ICS from {} after {} attempts",
                            redacted,
                            attempt + 1
                        )));
                    } else {
                        log::warn!(
                            "ICS fetch attempt {} failed for {}: {}",
                            attempt + 1,
                            redacted,
                            sanitized_error
                        );
                        thread::sleep(Duration::from_millis(self.retry_delay_ms));
                    }
                }
            }
        }

        Err(last_error.unwrap_or_else(|| anyhow!("Unknown ICS fetch error")))
    }

    fn fetch_once(&self, url: &str) -> Result<String> {
        let response = self
            .client
            .get(url)
            .send()
            .context("Network error during ICS fetch")?;

        let status = response.status();
        if status != StatusCode::OK {
            return Err(anyhow!("ICS fetch failed with HTTP status {}", status));
        }

        if let Some(content_length) = response.content_length() {
            if content_length > self.max_response_bytes as u64 {
                return Err(anyhow!(
                    "ICS response too large ({} bytes > {} bytes)",
                    content_length,
                    self.max_response_bytes
                ));
            }
        }

        Self::read_body(response, self.max_response_bytes)
    }

    fn read_body(body: impl Read, limit: usize) -> Result<String> {
        // Content-Length can be missing or refer to the encoded response.
        let mut bytes = Vec::new();
        body.take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .context("Failed to read ICS response body")?;
        anyhow::ensure!(bytes.len() <= limit, "ICS response exceeds {limit} bytes");
        let content = String::from_utf8(bytes).context("ICS response is not valid UTF-8")?;
        let calendar = content.trim_start_matches('\u{feff}').trim();
        anyhow::ensure!(
            calendar
                .lines()
                .next()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("BEGIN:VCALENDAR"))
                && calendar
                    .lines()
                    .next_back()
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case("END:VCALENDAR")),
            "Expected a complete ICS calendar"
        );
        Ok(content)
    }

    fn redact_url(url: &str) -> String {
        sanitizer::redact_url(url)
    }
}

#[cfg(test)]
mod tests {
    use super::IcsFetcher;

    #[test]
    fn unannounced_body_stops_one_byte_past_the_limit() {
        let mut input = std::io::Cursor::new(vec![b'x'; 256]);
        assert!(IcsFetcher::read_body(&mut input, 32).is_err());
        assert_eq!(input.position(), 33);
        let calendar = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";
        assert_eq!(
            IcsFetcher::read_body(calendar.as_bytes(), calendar.len()).unwrap(),
            calendar
        );
        assert!(IcsFetcher::read_body(&b"BEGIN:VCALENDAR"[..], 256).is_err());
        assert!(IcsFetcher::read_body(&[0xff][..], 256).is_err());
    }

    #[test]
    fn test_redact_url_google_ics() {
        let redacted = IcsFetcher::redact_url(
            "https://calendar.google.com/calendar/ical/debp200517%40gmail.com/private-token/basic.ics",
        );
        assert_eq!(
            redacted,
            "https://calendar.google.com/calendar/ical/***redacted***"
        );
    }

    #[test]
    fn test_redact_url_fallback() {
        let redacted = IcsFetcher::redact_url("https://example.com/calendar.ics");
        assert_eq!(redacted, "***redacted-url***");
    }
}
