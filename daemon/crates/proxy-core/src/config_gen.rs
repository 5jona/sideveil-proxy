//! Safe runtime `ClashMeta` (Mihomo) configuration synthesizer.
//!
//! Preserves subscription `proxies`, `proxy-groups`, `proxy-providers`, `rule-providers`,
//! and `rules` while enforcing `SideVeil` security and Android dual-stack routing invariants.

mod dns;
#[cfg(test)]
mod tests;

use serde_yaml_ng::{Mapping, Value};

use self::dns::{
    DEFAULT_DOMESTIC_DOH_NAMESERVERS, DEFAULT_FALLBACK_NAMESERVERS, DEFAULT_PLAIN_NAMESERVERS,
    apply_dns_block,
};
use crate::subscription::{SubscriptionError, parse_clash_yaml_mapping};
use crate::types::{DnsEnhancedMode, ProxyAdvancedConfig, ProxyMode, RoutingMode};

/// Conflicting listener and external UI keys stripped from subscription root mappings.
const CONFLICTING_ROOT_KEYS: &[&str] = &[
    "port",
    "socks-port",
    "redir-port",
    "tproxy-port",
    "external-ui",
    "external-controller-tls",
];

/// Default IPv4 point-to-point CIDR assigned to the Mihomo Android TUN interface.
pub const DEFAULT_TUN_INET4_ADDRESS: &str = "172.19.0.1/30";
/// Default IPv6 point-to-point CIDR assigned to the Mihomo Android TUN interface.
pub const DEFAULT_TUN_INET6_ADDRESS: &str = "fdfe:dcba:9876::1/126";
/// Default TUN interface MTU.
pub const DEFAULT_TUN_MTU: u16 = 1500;
/// Default IPv4 Fake-IP CIDR pool.
pub const DEFAULT_FAKE_IP_RANGE: &str = "198.18.0.1/16";
/// Default IPv6 Fake-IP CIDR pool.
pub const DEFAULT_FAKE_IP_RANGE6: &str = "fc00::/18";

/// Errors returned while synthesizing a hardened Mihomo runtime configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigGenError {
    /// Input subscription YAML failed validation.
    #[error("subscription validation failed: {0}")]
    Subscription(#[from] SubscriptionError),

    /// YAML serialization or deserialization failed.
    #[error("YAML processing failed: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),
}

/// Runtime parameters injected into a synthesized Mihomo configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeConfigOptions {
    /// Local loopback HTTP/SOCKS5 mixed listener port.
    pub mixed_port: u16,
    /// Loopback External Controller bind address (e.g. `127.0.0.1:19090`).
    pub controller_addr: String,
    /// Ephemeral bearer secret protecting the External Controller API.
    pub controller_secret: String,
    /// Active ClashMeta traffic routing mode (`rule`, `global`, or `direct`).
    pub proxy_mode: ProxyMode,
    /// Android traffic capture mode (`tun` or `local`).
    pub routing_mode: RoutingMode,
    /// Name of the Android TUN network interface (e.g. `sideveil-tun0`).
    pub tun_device: String,
    /// Linux fwmark applied to Mihomo outbound sockets to bypass TUN policy routing.
    pub routing_mark: u32,
}

/// Extensible Mihomo config synthesis policy and dual-stack DNS/TUN tuning options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxySynthesisOptions {
    /// Mihomo runtime log level (`"warning"` by default).
    pub log_level: String,
    /// Enable IPv6 outbound dialing, TUN `inet6-address`, and DNS resolution (`true` by default).
    pub ipv6: bool,
    /// Enable unified latency measurement excluding handshake overhead (`true` by default).
    pub unified_delay: bool,
    /// Enable concurrent TCP dialing across resolved IPs (`true` by default).
    pub tcp_concurrent: bool,
    /// Permit LAN clients to connect to the local mixed listener (`false` by default).
    pub allow_lan: bool,
    /// Inject a TLS/HTTP/QUIC domain sniffer block (`true` by default).
    pub sniff_enabled: bool,
    /// DNS enhanced interception mode (`fake-ip` by default, or `redir-host`).
    pub dns_enhanced_mode: DnsEnhancedMode,
    /// Userspace TUN TCP/IP stack implementation (`"mixed"` by default).
    pub tun_stack: String,
    /// Loopback DNS listener address (`"127.0.0.1:1053"` by default).
    pub dns_listen: String,
    /// Fake-IP IPv4 CIDR pool (`"198.18.0.1/16"` by default).
    pub fake_ip_range: String,
    /// Fake-IP IPv6 CIDR pool (`"fc00::/18"` by default).
    pub fake_ip_range6: String,
    /// Plain bootstrap/proxy-server nameservers (`223.5.5.5`, `119.29.29.29`).
    pub default_nameservers: Vec<String>,
    /// Domestic DoH resolvers used for `nameserver` and `geosite:cn,private`.
    pub domestic_doh_nameservers: Vec<String>,
    /// Remote DoH fallback resolvers (`1.1.1.1`, `8.8.8.8`).
    pub fallback_nameservers: Vec<String>,
}

impl Default for ProxySynthesisOptions {
    fn default() -> Self {
        Self {
            log_level: "warning".to_owned(),
            ipv6: true,
            unified_delay: true,
            tcp_concurrent: true,
            allow_lan: false,
            sniff_enabled: true,
            dns_enhanced_mode: DnsEnhancedMode::FakeIp,
            tun_stack: "mixed".to_owned(),
            dns_listen: "127.0.0.1:1053".to_owned(),
            fake_ip_range: DEFAULT_FAKE_IP_RANGE.to_owned(),
            fake_ip_range6: DEFAULT_FAKE_IP_RANGE6.to_owned(),
            default_nameservers: DEFAULT_PLAIN_NAMESERVERS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            domestic_doh_nameservers: DEFAULT_DOMESTIC_DOH_NAMESERVERS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            fallback_nameservers: DEFAULT_FALLBACK_NAMESERVERS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
        }
    }
}

impl ProxySynthesisOptions {
    /// Builds synthesis options from persisted [`ProxyAdvancedConfig`].
    pub fn from_advanced(cfg: &ProxyAdvancedConfig) -> Self {
        Self {
            log_level: cfg.log_level.as_mihomo_str().to_owned(),
            ipv6: cfg.ipv6,
            unified_delay: cfg.unified_delay,
            tcp_concurrent: cfg.tcp_concurrent,
            allow_lan: cfg.allow_lan,
            sniff_enabled: cfg.sniff_enabled,
            dns_enhanced_mode: cfg.dns_enhanced_mode,
            tun_stack: cfg.tun_stack.as_mihomo_str().to_owned(),
            ..Self::default()
        }
    }
}

pub(super) fn ykey(k: &str) -> Value {
    Value::String(k.to_owned())
}

pub(super) fn ystr(s: &str) -> Value {
    Value::String(s.to_owned())
}

pub(super) fn ystr_seq<S: AsRef<str>>(items: &[S]) -> Value {
    Value::Sequence(items.iter().map(|s| ystr(s.as_ref())).collect())
}

/// Synthesizes a hardened Mihomo runtime YAML configuration from a raw subscription YAML
/// using [`ProxySynthesisOptions::default()`].
pub fn synthesize_mihomo_config(
    raw_yaml: &str,
    opts: &RuntimeConfigOptions,
) -> Result<String, ConfigGenError> {
    synthesize_mihomo_config_with_options(raw_yaml, opts, &ProxySynthesisOptions::default())
}

/// Synthesizes a hardened Mihomo runtime YAML configuration with explicit [`ProxySynthesisOptions`].
pub fn synthesize_mihomo_config_with_options(
    raw_yaml: &str,
    opts: &RuntimeConfigOptions,
    synthesis: &ProxySynthesisOptions,
) -> Result<String, ConfigGenError> {
    let (mut root, _parsed_sub) = parse_clash_yaml_mapping(raw_yaml)?;

    for key in CONFLICTING_ROOT_KEYS {
        root.remove(ykey(key));
    }

    root.insert(ykey("mixed-port"), Value::Number(opts.mixed_port.into()));
    root.insert(ykey("allow-lan"), Value::Bool(synthesis.allow_lan));
    root.insert(
        ykey("bind-address"),
        ystr(if synthesis.allow_lan {
            "*"
        } else {
            "127.0.0.1"
        }),
    );
    root.insert(ykey("mode"), ystr(opts.proxy_mode.as_mihomo_str()));
    root.insert(ykey("log-level"), ystr(&synthesis.log_level));
    root.insert(ykey("external-controller"), ystr(&opts.controller_addr));
    root.insert(ykey("secret"), ystr(&opts.controller_secret));
    root.insert(ykey("ipv6"), Value::Bool(synthesis.ipv6));
    root.insert(ykey("unified-delay"), Value::Bool(synthesis.unified_delay));
    root.insert(
        ykey("tcp-concurrent"),
        Value::Bool(synthesis.tcp_concurrent),
    );
    root.insert(ykey("find-process-mode"), ystr("off"));

    apply_profile_block(&mut root);

    if opts.routing_mode == RoutingMode::Tun {
        root.insert(
            ykey("routing-mark"),
            Value::Number(opts.routing_mark.into()),
        );
    } else {
        root.remove(ykey("routing-mark"));
    }

    root.insert(ykey("tun"), build_tun_block(opts, synthesis));
    apply_dns_block(&mut root, synthesis);
    if synthesis.sniff_enabled {
        root.insert(ykey("sniffer"), build_sniffer_block());
    } else {
        root.remove(ykey("sniffer"));
    }

    let out = serde_yaml_ng::to_string(&Value::Mapping(root))?;
    Ok(out)
}

fn apply_profile_block(root: &mut Mapping) {
    let profile_key = ykey("profile");
    let mut profile = root
        .get(&profile_key)
        .and_then(Value::as_mapping)
        .cloned()
        .unwrap_or_default();
    profile.insert(ykey("store-selected"), Value::Bool(true));
    profile.insert(ykey("store-fake-ip"), Value::Bool(true));
    root.insert(profile_key, Value::Mapping(profile));
}

fn build_sniffer_block() -> Value {
    let mut sniffer = Mapping::new();
    sniffer.insert(ykey("enable"), Value::Bool(true));
    sniffer.insert(ykey("force-dns-mapping"), Value::Bool(true));
    sniffer.insert(ykey("parse-pure-ip"), Value::Bool(true));

    let mut protocols = Mapping::new();

    let mut tls = Mapping::new();
    tls.insert(
        ykey("ports"),
        Value::Sequence(vec![
            Value::Number(443u16.into()),
            Value::Number(8443u16.into()),
            Value::Number(5228u16.into()),
            Value::Number(5229u16.into()),
            Value::Number(5230u16.into()),
        ]),
    );
    tls.insert(ykey("override-destination"), Value::Bool(true));
    protocols.insert(ykey("TLS"), Value::Mapping(tls));

    let mut http = Mapping::new();
    http.insert(
        ykey("ports"),
        Value::Sequence(vec![Value::Number(80u16.into()), ystr("8080-8880")]),
    );
    http.insert(ykey("override-destination"), Value::Bool(true));
    protocols.insert(ykey("HTTP"), Value::Mapping(http));

    let mut quic = Mapping::new();
    quic.insert(
        ykey("ports"),
        Value::Sequence(vec![
            Value::Number(443u16.into()),
            Value::Number(8443u16.into()),
        ]),
    );
    quic.insert(ykey("override-destination"), Value::Bool(true));
    protocols.insert(ykey("QUIC"), Value::Mapping(quic));

    sniffer.insert(ykey("sniff"), Value::Mapping(protocols));
    sniffer.insert(
        ykey("skip-domain"),
        ystr_seq(&["Mijia Cloud", "+.push.apple.com"]),
    );
    Value::Mapping(sniffer)
}

fn build_tun_block(opts: &RuntimeConfigOptions, synthesis: &ProxySynthesisOptions) -> Value {
    let mut tun = Mapping::new();
    tun.insert(
        ykey("enable"),
        Value::Bool(opts.routing_mode == RoutingMode::Tun),
    );
    tun.insert(ykey("device"), ystr(&opts.tun_device));
    tun.insert(ykey("stack"), ystr(&synthesis.tun_stack));
    tun.insert(ykey("mtu"), Value::Number(DEFAULT_TUN_MTU.into()));
    tun.insert(
        ykey("inet4-address"),
        ystr_seq(&[DEFAULT_TUN_INET4_ADDRESS]),
    );
    if synthesis.ipv6 {
        tun.insert(
            ykey("inet6-address"),
            ystr_seq(&[DEFAULT_TUN_INET6_ADDRESS]),
        );
    }
    tun.insert(ykey("auto-route"), Value::Bool(false));
    tun.insert(ykey("auto-detect-interface"), Value::Bool(true));
    tun.insert(ykey("strict-route"), Value::Bool(false));
    tun.insert(ykey("dns-hijack"), ystr_seq(&["any:53", "tcp://any:53"]));
    Value::Mapping(tun)
}
