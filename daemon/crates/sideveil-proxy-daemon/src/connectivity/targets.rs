//! Probe target definitions and HTTP status classifiers for [`super::run_connectivity_test`].

use proxy_core::rpc::{SiteProbeCategory, SiteProbeStatus};

const MIUI_204_URL: &str = "http://connect.rom.miui.com/generate_204";
const HICLOUD_204_URL: &str = "https://connectivitycheck.platform.hicloud.com/generate_204";

pub(super) type StatusClassifier = fn(u16) -> (SiteProbeStatus, Option<&'static str>);

pub(super) struct ProxySiteTarget {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    pub(super) category: SiteProbeCategory,
    pub(super) url: &'static str,
    pub(super) follow_redirects: bool,
    pub(super) classify: StatusClassifier,
}

pub(super) const CN_PRIMARY: ProxySiteTarget = ProxySiteTarget {
    id: "cn_direct",
    name: "Domestic",
    category: SiteProbeCategory::Domestic,
    url: MIUI_204_URL,
    follow_redirects: false,
    classify: classify_204_or_200,
};

pub(super) const CN_FALLBACK: ProxySiteTarget = ProxySiteTarget {
    url: HICLOUD_204_URL,
    ..CN_PRIMARY
};

pub(super) const PROXY_TARGETS: [ProxySiteTarget; 6] = [
    ProxySiteTarget {
        id: "google",
        name: "Google",
        category: SiteProbeCategory::Global,
        url: "http://connectivitycheck.gstatic.com/generate_204",
        follow_redirects: false,
        classify: classify_204_or_200,
    },
    ProxySiteTarget {
        id: "github",
        name: "GitHub",
        category: SiteProbeCategory::Global,
        url: "https://github.com",
        follow_redirects: true,
        classify: classify_2xx_or_3xx,
    },
    ProxySiteTarget {
        id: "youtube",
        name: "YouTube",
        category: SiteProbeCategory::Streaming,
        url: "https://www.youtube.com/generate_204",
        follow_redirects: false,
        classify: classify_204_or_200,
    },
    ProxySiteTarget {
        id: "openai",
        name: "OpenAI",
        category: SiteProbeCategory::Ai,
        url: "https://api.openai.com/v1/models",
        follow_redirects: false,
        classify: classify_openai_status,
    },
    ProxySiteTarget {
        id: "claude",
        name: "Claude",
        category: SiteProbeCategory::Ai,
        url: "https://api.anthropic.com/v1/messages",
        follow_redirects: false,
        classify: classify_claude_status,
    },
    ProxySiteTarget {
        id: "netflix",
        name: "Netflix",
        category: SiteProbeCategory::Streaming,
        url: "https://www.netflix.com/title/81280792",
        follow_redirects: true,
        classify: classify_netflix_status,
    },
];

pub(crate) const fn classify_204_or_200(code: u16) -> (SiteProbeStatus, Option<&'static str>) {
    match code {
        200 | 204 => (SiteProbeStatus::Ok, None),
        300..=399 => (SiteProbeStatus::Restricted, Some("Redirected")),
        _ => (SiteProbeStatus::Failed, Some("HTTP status error")),
    }
}

pub(crate) const fn classify_2xx_or_3xx(code: u16) -> (SiteProbeStatus, Option<&'static str>) {
    match code {
        200..=399 => (SiteProbeStatus::Ok, None),
        403 | 451 => (SiteProbeStatus::Restricted, Some("Access restricted")),
        _ => (SiteProbeStatus::Failed, Some("HTTP status error")),
    }
}

pub(crate) const fn classify_openai_status(code: u16) -> (SiteProbeStatus, Option<&'static str>) {
    match code {
        200 | 401 => (SiteProbeStatus::Ok, None),
        403 | 451 => (
            SiteProbeStatus::Restricted,
            Some("Region or ASN restricted"),
        ),
        _ => (SiteProbeStatus::Failed, Some("Service unreachable")),
    }
}

pub(crate) const fn classify_claude_status(code: u16) -> (SiteProbeStatus, Option<&'static str>) {
    match code {
        200 | 400 | 401 | 405 => (SiteProbeStatus::Ok, None),
        403 | 451 => (
            SiteProbeStatus::Restricted,
            Some("Region or ASN restricted"),
        ),
        _ => (SiteProbeStatus::Failed, Some("Service unreachable")),
    }
}

pub(crate) const fn classify_netflix_status(code: u16) -> (SiteProbeStatus, Option<&'static str>) {
    match code {
        200 => (SiteProbeStatus::Ok, None),
        300..=399 => (SiteProbeStatus::Restricted, Some("Redirected")),
        404 => (SiteProbeStatus::Restricted, Some("Originals only")),
        403 => (SiteProbeStatus::Restricted, Some("Region restricted")),
        _ => (SiteProbeStatus::Failed, Some("Service unreachable")),
    }
}
