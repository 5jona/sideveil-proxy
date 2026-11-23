//! Async HTTP subscription fetcher using ClashMeta User-Agent and bounded response size.

use std::time::Duration;

use proxy_core::subscription::{parse_user_info, validate_subscription_url};
use proxy_core::types::SubscriptionUserInfo;
use reqwest::Client;
use thiserror::Error;

const MAX_SUBSCRIPTION_BYTES: usize = 8 * 1024 * 1024;
const CLASH_META_USER_AGENT: &str = "clash.meta/mihomo";

#[derive(Debug, Error)]
pub enum FetchError {
    #[error("invalid subscription url: {0}")]
    InvalidUrl(String),
    #[error("network request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("subscription endpoint returned HTTP {0}")]
    Status(u16),
    #[error("subscription payload exceeds 8 MiB limit")]
    TooLarge,
    #[error("subscription payload is not valid UTF-8")]
    InvalidUtf8,
}

#[derive(Debug, Clone)]
pub struct FetchedSubscription {
    pub raw_yaml: String,
    pub user_info: Option<SubscriptionUserInfo>,
}

pub async fn fetch_subscription(url: &str) -> Result<FetchedSubscription, FetchError> {
    validate_subscription_url(url).map_err(|e| FetchError::InvalidUrl(e.to_string()))?;

    let client = Client::builder()
        .user_agent(CLASH_META_USER_AGENT)
        .timeout(Duration::from_secs(15))
        .build()?;

    let resp = client.get(url).send().await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(FetchError::Status(status.as_u16()));
    }

    let user_info = resp
        .headers()
        .get("subscription-userinfo")
        .and_then(|val| val.to_str().ok())
        .and_then(parse_user_info);

    if let Some(len) = resp.content_length()
        && len as usize > MAX_SUBSCRIPTION_BYTES
    {
        return Err(FetchError::TooLarge);
    }

    let bytes = resp.bytes().await?;
    if bytes.len() > MAX_SUBSCRIPTION_BYTES {
        return Err(FetchError::TooLarge);
    }

    let raw_yaml = String::from_utf8(bytes.to_vec()).map_err(|_| FetchError::InvalidUtf8)?;
    Ok(FetchedSubscription {
        raw_yaml,
        user_info,
    })
}
