//! `ClashMeta` (Mihomo) subscription YAML validation, `Subscription-Userinfo` header parsing,
//! and URL validation/redaction helpers.

use serde_yaml_ng::{Mapping, Value};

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

/// Parses and validates a raw `ClashMeta` (Mihomo) YAML configuration string.
pub fn parse_clash_yaml(raw_yaml: &str) -> Result<ParsedSubscription, SubscriptionError> {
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

    Ok(ParsedSubscription {
        node_count: proxy_names.len(),
        group_count: group_names.len(),
        proxy_names,
        group_names,
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_CLASH_META_YAML: &str = r#"
mixed-port: 7890
proxies:
  - { name: "Node-VLESS-01", type: vless, server: node-alpha.example.invalid, port: 443, uuid: "00000000-0000-0000-0000-000000000001", tls: true }
  - { name: "Node-Hy2-02", type: hysteria2, server: node-beta.example.invalid, port: 8443, password: "placeholder-password" }
  - { name: "Node-SS-03", type: ss, server: node-gamma.example.invalid, port: 8388, cipher: aes-256-gcm, password: "placeholder-password" }
proxy-groups:
  - { name: "PROXY", type: select, proxies: ["AUTO", "Node-VLESS-01", "Node-Hy2-02", "Node-SS-03"] }
  - { name: "AUTO", type: url-test, url: "https://www.gstatic.com/generate_204", interval: 300, proxies: ["Node-VLESS-01", "Node-Hy2-02"] }
rules:
  - MATCH,PROXY
"#;

    #[test]
    fn parse_valid_clash_meta_yaml_extracts_nodes_and_groups() {
        let parsed = parse_clash_yaml(SAMPLE_CLASH_META_YAML).expect("valid ClashMeta YAML");
        assert_eq!(parsed.node_count, 3);
        assert_eq!(parsed.group_count, 2);
        assert_eq!(
            parsed.proxy_names,
            vec!["Node-VLESS-01", "Node-Hy2-02", "Node-SS-03"]
        );
        assert_eq!(parsed.group_names, vec!["PROXY", "AUTO"]);
    }

    #[test]
    fn parse_provider_only_yaml_succeeds() {
        let yaml = r#"
proxy-providers:
  provider-alpha: { type: http, url: "https://sub.example.invalid/p.yaml", path: ./p/a.yaml }
proxy-groups:
  - { name: "SelectGroup", type: select, use: [provider-alpha] }
"#;
        let parsed = parse_clash_yaml(yaml).expect("provider-only YAML should succeed");
        assert_eq!(parsed.node_count, 0);
        assert_eq!(parsed.group_count, 1);
        assert_eq!(parsed.proxy_names, Vec::<String>::new());
        assert_eq!(parsed.group_names, vec!["SelectGroup"]);
    }

    #[test]
    fn parse_empty_or_invalid_yaml_fails() {
        for bad in ["", "- just\n- a\n- list\n"] {
            assert!(matches!(
                parse_clash_yaml(bad),
                Err(SubscriptionError::TopLevelNotMapping)
            ));
        }
        assert!(matches!(
            parse_clash_yaml("mixed-port: 7890\nproxies: []\n"),
            Err(SubscriptionError::NoProxies)
        ));
        assert!(matches!(
            parse_clash_yaml("proxies: [unclosed"),
            Err(SubscriptionError::Yaml(_))
        ));
    }

    #[test]
    fn parse_user_info_handles_diverse_formats() {
        let full =
            parse_user_info("upload=1234; download=5678; total=100000; expire=1893456000").unwrap();
        assert_eq!(
            full,
            SubscriptionUserInfo {
                upload_bytes: 1234,
                download_bytes: 5678,
                total_bytes: 100_000,
                expire_epoch_secs: Some(1_893_456_000),
            }
        );

        let messy = parse_user_info(
            "  UPLOAD = 42 ; Download=99 ; total=1.5e10 ; expire=never ; extra=abc ",
        )
        .unwrap();
        assert_eq!(
            messy,
            SubscriptionUserInfo {
                upload_bytes: 42,
                download_bytes: 99,
                total_bytes: 0,
                expire_epoch_secs: None,
            }
        );

        assert!(parse_user_info("").is_none());
        assert!(parse_user_info("upload=1e5; download=NaN; foo=123").is_none());
    }

    #[test]
    fn redact_and_validate_url_enforces_security() {
        assert_eq!(
            redact_url("https://sub.example.invalid/api/v1/client/subscribe?token=secret"),
            "https://sub.example.invalid"
        );
        assert_eq!(
            redact_url("HTTPS://user:pass@sub.example.invalid:8443/sub?token=1#frag"),
            "https://sub.example.invalid:8443"
        );
        assert_eq!(
            redact_url("http://sub.example.invalid?token=secret"),
            "http://sub.example.invalid"
        );

        assert!(
            validate_subscription_url(
                "https://sub.example.invalid/api/v1/client/subscribe?token=placeholder"
            )
            .is_ok()
        );
        assert!(validate_subscription_url("http://127.0.0.1:8080/sub").is_ok());
        assert!(validate_subscription_url("").is_err());
        assert!(validate_subscription_url("ftp://sub.example.invalid/sub").is_err());
        assert!(validate_subscription_url("https:///no-host").is_err());
        assert!(validate_subscription_url("https://sub.example.invalid/sub\ninjected").is_err());
        assert!(validate_subscription_url("https://sub.example.invalid/with space").is_err());
    }
}
