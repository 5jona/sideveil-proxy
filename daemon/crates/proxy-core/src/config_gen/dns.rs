//! DNS block sanitization and synthesis helpers for Android `ClashMeta` (Mihomo) runtime configs.

use serde_yaml_ng::{Mapping, Value};

use super::{ProxySynthesisOptions, ykey, ystr, ystr_seq};
use crate::types::DnsEnhancedMode;

pub(super) const DEFAULT_PLAIN_NAMESERVERS: &[&str] = &["223.5.5.5", "119.29.29.29"];
pub(super) const DEFAULT_PROXY_SERVER_DOH_NAMESERVERS: &[&str] = &[
    "https://223.5.5.5/dns-query",
    "https://1.12.12.12/dns-query",
];
pub(super) const DEFAULT_DOMESTIC_DOH_NAMESERVERS: &[&str] = &[
    "https://dns.alidns.com/dns-query",
    "https://doh.pub/dns-query",
];
pub(super) const DEFAULT_FALLBACK_NAMESERVERS: &[&str] =
    &["https://1.1.1.1/dns-query", "https://8.8.8.8/dns-query"];

/// Android, GMS, FCM, NTP, and ColorOS domains excluded from Fake-IP mapping.
/// Note: `connectivitycheck.gstatic.com` is intentionally NOT listed here so domestic
/// resolvers never return defunct GGC CN IPs that trigger Android Wi-Fi/5G captive-portal warnings.
pub(super) const DEFAULT_FAKE_IP_FILTER: &[&str] = &[
    "*.lan",
    "*.local",
    "time.*.com",
    "+.pool.ntp.org",
    "+.msftconnecttest.com",
    "+.msftncsi.com",
    "+.mtalk.google.com",
    "alt1-mtalk.google.com",
    "alt2-mtalk.google.com",
    "alt3-mtalk.google.com",
    "alt4-mtalk.google.com",
    "alt5-mtalk.google.com",
    "alt6-mtalk.google.com",
    "alt7-mtalk.google.com",
    "alt8-mtalk.google.com",
    "+.oppomobile.com",
    "+.svr.oplus.com",
    "stun.*.*",
    "localhost.ptlogin2.qq.com",
];

fn is_android_system_resolver(entry: &Value) -> bool {
    entry
        .as_str()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("system"))
}

fn sanitize_dns_list(
    dns: &mut Mapping,
    key_name: &str,
    fallback_when_empty: Option<&[String]>,
    insert_when_missing: bool,
) {
    let key = ykey(key_name);
    match dns.get_mut(&key) {
        Some(Value::Sequence(seq)) => {
            seq.retain(|entry| !is_android_system_resolver(entry));
            if seq.is_empty() {
                if let Some(defaults) = fallback_when_empty {
                    *seq = defaults.iter().map(|s| ystr(s)).collect();
                } else {
                    dns.remove(&key);
                }
            }
        }
        Some(Value::String(s)) if s.trim().eq_ignore_ascii_case("system") => {
            if let Some(defaults) = fallback_when_empty {
                dns.insert(key, ystr_seq(defaults));
            } else {
                dns.remove(&key);
            }
        }
        None if insert_when_missing => {
            if let Some(defaults) = fallback_when_empty {
                dns.insert(key, ystr_seq(defaults));
            }
        }
        _ => {}
    }
}

fn apply_fake_ip_fields(dns: &mut Mapping, synthesis: &ProxySynthesisOptions) {
    if synthesis.dns_enhanced_mode != DnsEnhancedMode::FakeIp {
        dns.remove(ykey("fake-ip-range"));
        dns.remove(ykey("fake-ip-range6"));
        return;
    }

    if !dns.contains_key(ykey("fake-ip-range")) {
        dns.insert(ykey("fake-ip-range"), ystr(&synthesis.fake_ip_range));
    }
    if synthesis.ipv6 {
        if !dns.contains_key(ykey("fake-ip-range6")) {
            dns.insert(ykey("fake-ip-range6"), ystr(&synthesis.fake_ip_range6));
        }
    } else {
        dns.remove(ykey("fake-ip-range6"));
    }

    merge_fake_ip_filter(dns);
}

fn merge_fake_ip_filter(dns: &mut Mapping) {
    let key = ykey("fake-ip-filter");
    let mut merged: Vec<Value> = dns
        .get(&key)
        .and_then(Value::as_sequence)
        .cloned()
        .unwrap_or_default();

    for entry in DEFAULT_FAKE_IP_FILTER {
        let already_present = merged
            .iter()
            .filter_map(Value::as_str)
            .any(|existing| existing.eq_ignore_ascii_case(entry));
        if !already_present {
            merged.push(ystr(entry));
        }
    }
    dns.insert(key, Value::Sequence(merged));
}

fn is_encrypted_doh_or_dot(server: &str) -> bool {
    let lower = server.trim().to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("tls://")
        || lower.starts_with("quic://")
        || lower.starts_with("h3://")
}

/// Copies encrypted DoH/DoT rules from `nameserver-policy` into `proxy-server-nameserver-policy`
/// whenever `proxy-server-nameserver` is active, preventing anti-poisoning airport DoH policies
/// from being bypassed during outbound node hostname resolution.
fn sync_proxy_server_nameserver_policy(dns: &mut Mapping) {
    if !dns.contains_key(ykey("proxy-server-nameserver")) {
        return;
    }
    let Some(ns_policy) = dns
        .get(ykey("nameserver-policy"))
        .and_then(Value::as_mapping)
        .cloned()
    else {
        return;
    };

    let ps_policy_key = ykey("proxy-server-nameserver-policy");
    let mut ps_policy = dns
        .get(&ps_policy_key)
        .and_then(Value::as_mapping)
        .cloned()
        .unwrap_or_default();

    for (pattern, val) in ns_policy {
        if ps_policy.contains_key(&pattern) {
            continue;
        }
        match val {
            Value::Sequence(seq) => {
                let kept: Vec<Value> = seq
                    .into_iter()
                    .filter(|item| {
                        item.as_str().is_some_and(|s| {
                            !is_android_system_resolver(item) && is_encrypted_doh_or_dot(s)
                        })
                    })
                    .collect();
                if !kept.is_empty() {
                    ps_policy.insert(pattern, Value::Sequence(kept));
                }
            }
            Value::String(ref s) if is_encrypted_doh_or_dot(s) => {
                ps_policy.insert(pattern, val);
            }
            _ => {}
        }
    }

    if !ps_policy.is_empty() {
        dns.insert(ps_policy_key, Value::Mapping(ps_policy));
    }
}

pub(super) fn apply_dns_block(root: &mut Mapping, synthesis: &ProxySynthesisOptions) {
    let dns_key = ykey("dns");
    let has_enabled_dns = root
        .get(&dns_key)
        .and_then(Value::as_mapping)
        .and_then(|m| m.get(ykey("enable")))
        .and_then(Value::as_bool)
        == Some(true);

    if has_enabled_dns && let Some(Value::Mapping(existing_dns)) = root.get_mut(&dns_key) {
        existing_dns.insert(ykey("enable"), Value::Bool(true));
        existing_dns.insert(ykey("listen"), ystr(&synthesis.dns_listen));
        existing_dns.insert(ykey("ipv6"), Value::Bool(synthesis.ipv6));
        existing_dns.insert(
            ykey("enhanced-mode"),
            ystr(synthesis.dns_enhanced_mode.as_mihomo_str()),
        );
        // Preserve subscription `respect-rules`; forcing `true` + plaintext `proxy-server-nameserver`
        // bypasses subscription `nameserver-policy` anti-poisoning DoH resolvers.
        let explicit_respect_rules = existing_dns
            .get(ykey("respect-rules"))
            .and_then(Value::as_bool)
            == Some(true);
        apply_fake_ip_fields(existing_dns, synthesis);

        sanitize_dns_list(
            existing_dns,
            "default-nameserver",
            Some(&synthesis.default_nameservers),
            true,
        );
        if explicit_respect_rules {
            sanitize_dns_list(
                existing_dns,
                "proxy-server-nameserver",
                Some(&synthesis.proxy_server_nameservers),
                true,
            );
        } else {
            sanitize_dns_list(existing_dns, "proxy-server-nameserver", None, false);
        }
        sync_proxy_server_nameserver_policy(existing_dns);
        sanitize_dns_list(
            existing_dns,
            "nameserver",
            Some(&synthesis.domestic_doh_nameservers),
            true,
        );
        sanitize_dns_list(existing_dns, "fallback", None, false);
        return;
    }

    let mut dns = Mapping::new();
    dns.insert(ykey("enable"), Value::Bool(true));
    dns.insert(ykey("listen"), ystr(&synthesis.dns_listen));
    dns.insert(ykey("ipv6"), Value::Bool(synthesis.ipv6));
    dns.insert(
        ykey("enhanced-mode"),
        ystr(synthesis.dns_enhanced_mode.as_mihomo_str()),
    );
    dns.insert(ykey("respect-rules"), Value::Bool(true));
    apply_fake_ip_fields(&mut dns, synthesis);

    dns.insert(
        ykey("default-nameserver"),
        ystr_seq(&synthesis.default_nameservers),
    );
    dns.insert(
        ykey("proxy-server-nameserver"),
        ystr_seq(&synthesis.proxy_server_nameservers),
    );
    dns.insert(
        ykey("nameserver"),
        ystr_seq(&synthesis.domestic_doh_nameservers),
    );
    dns.insert(ykey("fallback"), ystr_seq(&synthesis.fallback_nameservers));

    let mut ns_policy = Mapping::new();
    ns_policy.insert(
        ykey("geosite:cn,private"),
        ystr_seq(&synthesis.domestic_doh_nameservers),
    );
    dns.insert(ykey("nameserver-policy"), Value::Mapping(ns_policy));

    let mut fallback_filter = Mapping::new();
    fallback_filter.insert(ykey("geoip"), Value::Bool(true));
    fallback_filter.insert(ykey("geoip-code"), ystr("CN"));
    fallback_filter.insert(ykey("ipcidr"), ystr_seq(&["240.0.0.0/4", "0.0.0.0/32"]));
    dns.insert(ykey("fallback-filter"), Value::Mapping(fallback_filter));
    root.insert(dns_key, Value::Mapping(dns));
}
