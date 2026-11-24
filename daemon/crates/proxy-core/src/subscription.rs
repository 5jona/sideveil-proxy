//! `ClashMeta` (Mihomo) subscription YAML validation, `Subscription-Userinfo` header parsing,
//! and URL validation/redaction helpers.

#[cfg(test)]
mod tests;
mod uri_decode;
mod uri_parsers;

use serde_yaml_ng::{Mapping, Value};

use self::uri_decode::try_decode_uri_subscription;
use crate::types::SubscriptionUserInfo;

/// Errors raised while validating subscription URLs or parsing ClashMeta YAML payloads.
#[derive(Debug, thiserror::Error)]
pub enum SubscriptionError {
    /// Raw YAML text failed syntax deserialization.
    #[error("failed to parse subscription YAML: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),

    /// Top-level YAML document was not a key-value mapping.
    #[error("subscription YAML top-level value must be a mapping")]
    TopLevelNotMapping,

    /// Subscription defined neither a non-empty `proxies` list nor `proxy-providers`.
    #[error("subscription contains neither non-empty 'proxies' nor 'proxy-providers'")]
    NoProxies,

    /// Subscription or delay-probe URL failed scheme/host safety checks.
    #[error("invalid subscription URL: {0}")]
    InvalidUrl(String),
}

/// Extracted proxy and strategy-group metadata from a validated ClashMeta subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSubscription {
    /// Count of named entries under `proxies`.
    pub node_count: usize,
    /// Count of named entries under `proxy-groups`.
    pub group_count: usize,
    /// Ordered list of proxy node names.
    pub proxy_names: Vec<String>,
    /// Ordered list of proxy group names.
    pub group_names: Vec<String>,
}

/// Parses and validates a raw `ClashMeta` (Mihomo) YAML configuration string,
/// returning both the root YAML mapping and extracted subscription metadata in a single pass.
pub(crate) fn parse_clash_yaml_mapping(
    raw_yaml: &str,
) -> Result<(Mapping, ParsedSubscription), SubscriptionError> {
    let parsed: Value = serde_yaml_ng::from_str(raw_yaml)?;
    let Value::Mapping(root) = parsed else {
        return Err(SubscriptionError::TopLevelNotMapping);
    };

    let proxy_names = extract_named_entries(&root, "proxies");
    let has_proxies = root
        .get(Value::String("proxies".to_owned()))
        .and_then(Value::as_sequence)
        .is_some_and(|seq| !seq.is_empty())
        && !proxy_names.is_empty();

    let has_providers = root
        .get(Value::String("proxy-providers".to_owned()))
        .and_then(Value::as_mapping)
        .is_some_and(|map| !map.is_empty());

    if !has_proxies && !has_providers {
        return Err(SubscriptionError::NoProxies);
    }

    let group_names = extract_named_entries(&root, "proxy-groups");
    let summary = ParsedSubscription {
        node_count: proxy_names.len(),
        group_count: group_names.len(),
        proxy_names,
        group_names,
    };

    Ok((root, summary))
}

/// Parses and validates a raw `ClashMeta` (Mihomo) YAML configuration string.
pub fn parse_clash_yaml(raw_yaml: &str) -> Result<ParsedSubscription, SubscriptionError> {
    let (_root, summary) = parse_clash_yaml_mapping(raw_yaml)?;
    Ok(summary)
}

/// Normalizes a raw subscription payload into validated ClashMeta YAML.
///
/// Accepts standard Clash/Mihomo YAML directly, or converts Base64-encoded / plain
/// proxy URI lists (`ss://`, `vmess://`, `vless://`, `trojan://`, `hysteria2://`, `hy2://`)
/// into a complete ClashMeta YAML document with `proxies`, `proxy-groups`, and `rules`.
pub fn normalize_subscription_payload(
    raw: &str,
) -> Result<(String, ParsedSubscription), SubscriptionError> {
    match parse_clash_yaml_mapping(raw) {
        Ok((_root, summary)) => Ok((raw.to_owned(), summary)),
        Err(yaml_err) => {
            if let Some(converted_yaml) = try_decode_uri_subscription(raw)
                && let Ok((_root, summary)) = parse_clash_yaml_mapping(&converted_yaml)
            {
                return Ok((converted_yaml, summary));
            }
            Err(yaml_err)
        }
    }
}

fn extract_named_entries(root: &Mapping, key: &str) -> Vec<String> {
    root.get(Value::String(key.to_owned()))
        .and_then(Value::as_sequence)
        .map(|seq| {
            seq.iter()
                .filter_map(|item| {
                    item.as_mapping()
                        .and_then(|map| map.get(Value::String("name".to_owned())))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Parses standard Clash `Subscription-Userinfo` header values such as
/// `upload=1234; download=5678; total=100000; expire=1893456000`.
pub fn parse_user_info(header_value: &str) -> Option<SubscriptionUserInfo> {
    let mut info = SubscriptionUserInfo::default();
    let mut matched = false;

    for part in header_value.split(';') {
        let Some((raw_key, raw_val)) = part.split_once('=') else {
            continue;
        };
        let Ok(value) = raw_val.trim().parse::<u64>() else {
            continue;
        };
        match raw_key.trim().to_ascii_lowercase().as_str() {
            "upload" => info.upload_bytes = value,
            "download" => info.download_bytes = value,
            "total" => info.total_bytes = value,
            "expire" => info.expire_epoch_secs = Some(value),
            _ => continue,
        }
        matched = true;
    }

    matched.then_some(info)
}

/// Redacts a subscription URL down to `scheme://host[:port]`, stripping credentials,
/// path segments, query parameters, and fragments so tokens never leak to UI or logs.
pub fn redact_url(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return "<invalid-url>".to_owned();
    };
    if scheme.is_empty()
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return "<invalid-url>".to_owned();
    }

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, hp)| hp)
        .trim();

    if host_port.is_empty() || host_port.starts_with(':') {
        return "<invalid-url>".to_owned();
    }

    format!("{}://{host_port}", scheme.to_ascii_lowercase())
}

/// Validates that a subscription URL is non-empty, free of whitespace/control characters,
/// uses `http://` or `https://`, and includes a non-empty host.
pub fn validate_subscription_url(raw_url: &str) -> Result<(), SubscriptionError> {
    if raw_url.is_empty() {
        return Err(SubscriptionError::InvalidUrl("empty URL".to_owned()));
    }
    if raw_url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(SubscriptionError::InvalidUrl(
            "whitespace or control characters are forbidden".to_owned(),
        ));
    }

    let Some((scheme, rest)) = raw_url.split_once("://") else {
        return Err(SubscriptionError::InvalidUrl("missing scheme".to_owned()));
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(SubscriptionError::InvalidUrl(
            "only http:// and https:// schemes are allowed".to_owned(),
        ));
    }

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let host = if let Some(bracketed) = host_port.strip_prefix('[') {
        bracketed.split_once(']').map_or("", |(h, _)| h)
    } else {
        host_port.split_once(':').map_or(host_port, |(h, _)| h)
    };

    if host.is_empty() {
        return Err(SubscriptionError::InvalidUrl("empty host".to_owned()));
    }
    Ok(())
}
