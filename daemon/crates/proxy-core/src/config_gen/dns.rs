//! DNS block sanitization and synthesis helpers for Android `ClashMeta` (Mihomo) runtime configs.

use serde_yaml_ng::{Mapping, Value};

use super::{ProxySynthesisOptions, ykey, ystr, ystr_seq};
use crate::types::DnsEnhancedMode;

pub(super) const DEFAULT_PLAIN_NAMESERVERS: &[&str] = &["223.5.5.5", "119.29.29.29"];
pub(super) const DEFAULT_FALLBACK_NAMESERVERS: &[&str] =
    &["https://1.1.1.1/dns-query", "https://8.8.8.8/dns-query"];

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
            if seq.is_empty()
                && let Some(defaults) = fallback_when_empty
            {
                *seq = defaults.iter().map(|s| ystr(s)).collect();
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
        if synthesis.dns_enhanced_mode == DnsEnhancedMode::FakeIp
            && !existing_dns.contains_key(ykey("fake-ip-range"))
        {
            existing_dns.insert(ykey("fake-ip-range"), ystr(&synthesis.fake_ip_range));
        }
        sanitize_dns_list(
            existing_dns,
            "default-nameserver",
            Some(&synthesis.default_nameservers),
            true,
        );
        sanitize_dns_list(
            existing_dns,
            "nameserver",
            Some(&synthesis.default_nameservers),
            false,
        );
        sanitize_dns_list(existing_dns, "fallback", None, false);

        // Preserve subscription-defined `nameserver-policy` for proxy server hostnames;
        // only inject `proxy-server-nameserver` if the subscription defines neither.
        if !existing_dns.contains_key(ykey("proxy-server-nameserver"))
            && !existing_dns.contains_key(ykey("nameserver-policy"))
        {
            existing_dns.insert(
                ykey("proxy-server-nameserver"),
                ystr_seq(&synthesis.default_nameservers),
            );
        }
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
    if synthesis.dns_enhanced_mode == DnsEnhancedMode::FakeIp {
        dns.insert(ykey("fake-ip-range"), ystr(&synthesis.fake_ip_range));
    }
    dns.insert(
        ykey("default-nameserver"),
        ystr_seq(&synthesis.default_nameservers),
    );
    dns.insert(
        ykey("proxy-server-nameserver"),
        ystr_seq(&synthesis.default_nameservers),
    );
    dns.insert(ykey("nameserver"), ystr_seq(&synthesis.default_nameservers));
    dns.insert(ykey("fallback"), ystr_seq(&synthesis.fallback_nameservers));
    let mut fallback_filter = Mapping::new();
    fallback_filter.insert(ykey("geoip"), Value::Bool(true));
    fallback_filter.insert(ykey("geoip-code"), ystr("CN"));
    fallback_filter.insert(ykey("ipcidr"), ystr_seq(&["240.0.0.0/4", "0.0.0.0/32"]));
    dns.insert(ykey("fallback-filter"), Value::Mapping(fallback_filter));
    root.insert(dns_key, Value::Mapping(dns));
}
