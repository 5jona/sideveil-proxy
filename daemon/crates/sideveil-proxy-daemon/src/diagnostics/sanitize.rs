//! Privacy redaction for Mihomo core `stderr` log tail included in diagnostics responses.

use proxy_core::subscription::redact_url;

pub(super) const MAX_CORE_LOG_TAIL_LINES: usize = 20;

const HTTP_SCHEMES: &[&str] = &["https://", "http://", "wss://", "ws://"];
const PROXY_URI_SCHEMES: &[&str] = &[
    "hysteria2://",
    "anytls://",
    "trojan://",
    "vmess://",
    "vless://",
    "tuic://",
    "hy2://",
    "ss://",
];
const SENSITIVE_KEYS: &[&str] = &[
    "password", "passwd", "secret", "token", "apikey", "api_key", "uuid", "auth", "pwd", "key",
];

/// Keeps up to the last 20 non-empty lines and redacts URLs, proxy URIs, Bearer tokens,
/// ephemeral `sv-*` controller secrets, and sensitive `key=value` / `key:value` fields.
pub(super) fn sanitize_core_log_tail(raw_lines: &[String]) -> Option<Vec<String>> {
    let non_empty: Vec<&str> = raw_lines
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if non_empty.is_empty() {
        return None;
    }
    let start = non_empty.len().saturating_sub(MAX_CORE_LOG_TAIL_LINES);
    let cleaned: Vec<String> = non_empty[start..]
        .iter()
        .map(|line| redact_log_line(line))
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

pub(super) fn redact_log_line(line: &str) -> String {
    let step1 = redact_urls_and_uris(line);
    let step2 = redact_bearer_and_sv_tokens(&step1);
    redact_sensitive_kv(&step2)
}

fn is_url_delimiter(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | ')' | ']' | '>' | ',' | ';')
}

fn redact_urls_and_uris(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;

    while i < input.len() {
        let rest_lower = &lower[i..];
        let matched_http = HTTP_SCHEMES.iter().find(|&&s| rest_lower.starts_with(s));
        let matched_proxy = if matched_http.is_none() {
            PROXY_URI_SCHEMES
                .iter()
                .find(|&&s| rest_lower.starts_with(s))
        } else {
            None
        };

        if matched_http.is_some() || matched_proxy.is_some() {
            let end = input[i..]
                .find(is_url_delimiter)
                .map_or(input.len(), |off| i + off);
            if matched_http.is_some() {
                out.push_str(&redact_url(&input[i..end]));
            } else {
                out.push_str("<redacted-proxy-uri>");
            }
            i = end;
            continue;
        }

        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn redact_bearer_and_sv_tokens(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;

    while i < input.len() {
        if lower[i..].starts_with("bearer ") && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            out.push_str(&input[i..i + 7]);
            let val_start = i + 7;
            let val_end = input[val_start..]
                .find(is_url_delimiter)
                .map_or(input.len(), |off| val_start + off);
            out.push_str("<redacted>");
            i = val_end;
            continue;
        }
        if lower[i..].starts_with("sv-") && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric()) {
            let hex_start = i + 3;
            let hex_len = bytes[hex_start..]
                .iter()
                .take_while(|b| b.is_ascii_hexdigit())
                .count();
            if hex_len >= 16 {
                out.push_str("sv-<redacted>");
                i = hex_start + hex_len;
                continue;
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn redact_sensitive_kv(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;

    while i < input.len() {
        let at_boundary = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if at_boundary
            && let Some(&key) = SENSITIVE_KEYS.iter().find(|&&k| lower[i..].starts_with(k))
        {
            let after_key = i + key.len();
            if let Some(&sep) = bytes.get(after_key)
                && (sep == b'=' || sep == b':')
            {
                let mut val_start = after_key + 1;
                while bytes.get(val_start) == Some(&b' ') {
                    val_start += 1;
                }
                let quoted = bytes
                    .get(val_start)
                    .copied()
                    .filter(|&b| b == b'"' || b == b'\'');
                let val_end = if let Some(q) = quoted {
                    let inner = val_start + 1;
                    input[inner..]
                        .find(char::from(q))
                        .map_or(input.len(), |off| inner + off + 1)
                } else {
                    input[val_start..]
                        .find(is_url_delimiter)
                        .map_or(input.len(), |off| val_start + off)
                };
                if val_end > val_start {
                    out.push_str(&input[i..val_start]);
                    out.push_str("<redacted>");
                    i = val_end;
                    continue;
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_core_log_tail_limits_to_20_and_redacts_secrets() {
        assert_eq!(sanitize_core_log_tail(&[]), None);
        assert_eq!(sanitize_core_log_tail(&["   ".to_owned()]), None);

        let mut lines: Vec<String> = (0..25).map(|i| format!("line-{i:02}")).collect();
        lines.push(
            "ERR fetch https://user:pw@sub.example.invalid:8443/api/v1/sub?token=abc123 failed"
                .to_owned(),
        );
        lines.push(
            "WARN auth Bearer super-secret-jwt secret=sv-0123456789abcdef0123456789abcdef password=\"my-pass\" vless://uuid@node.example.invalid:443?pbk=pub"
                .to_owned(),
        );

        let sanitized = sanitize_core_log_tail(&lines).expect("non-empty tail");
        assert_eq!(sanitized.len(), 20);
        assert_eq!(sanitized[0], "line-07");

        let url_line = &sanitized[18];
        assert!(url_line.contains("https://sub.example.invalid:8443"));
        assert!(!url_line.contains("user:pw"));
        assert!(!url_line.contains("api/v1"));
        assert!(!url_line.contains("abc123"));

        let secret_line = &sanitized[19];
        assert!(secret_line.contains("Bearer <redacted>"));
        assert!(secret_line.contains("secret=<redacted>"));
        assert!(secret_line.contains("password=<redacted>"));
        assert!(secret_line.contains("<redacted-proxy-uri>"));
        assert!(!secret_line.contains("super-secret-jwt"));
        assert!(!secret_line.contains("0123456789abcdef"));
        assert!(!secret_line.contains("my-pass"));
        assert!(!secret_line.contains("pbk=pub"));
    }
}
