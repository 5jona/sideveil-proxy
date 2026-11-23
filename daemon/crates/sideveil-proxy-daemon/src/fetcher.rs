//! Async HTTP subscription fetcher using a shared client, ClashMeta User-Agent,
//! redirect URL re-validation, and streaming response byte-cap.

use std::sync::OnceLock;
use std::time::Duration;

use proxy_core::subscription::{parse_user_info, validate_subscription_url};
use proxy_core::types::SubscriptionUserInfo;
use reqwest::Client;
use reqwest::redirect::Policy;
use thiserror::Error;

const MAX_SUBSCRIPTION_BYTES: usize = 8 * 1024 * 1024;
const MAX_REDIRECTS: usize = 10;
const CLASH_META_USER_AGENT: &str = "clash.meta/mihomo";

/// Errors raised while downloading a remote ClashMeta subscription over HTTP(S).
#[derive(Debug, Error)]
pub enum FetchError {
    /// Initial or redirected subscription URL failed scheme/host safety checks.
    #[error("invalid subscription url: {0}")]
    InvalidUrl(String),
    /// Shared `reqwest::Client` initialization failed.
    #[error("http client initialization failed: {0}")]
    ClientInit(String),
    /// Underlying HTTP transport or redirect policy error.
    #[error("network request failed: {0}")]
    Http(#[from] reqwest::Error),
    /// Remote server returned a non-2xx HTTP status code.
    #[error("subscription endpoint returned HTTP {0}")]
    Status(u16),
    /// Subscription payload exceeded the 8 MiB streaming limit.
    #[error("subscription payload exceeds 8 MiB limit")]
    TooLarge,
    /// Subscription payload bytes were not valid UTF-8 text.
    #[error("subscription payload is not valid UTF-8")]
    InvalidUtf8,
}

/// Downloaded ClashMeta subscription YAML payload and optional `Subscription-Userinfo` header data.
#[derive(Debug, Clone)]
pub struct FetchedSubscription {
    /// Raw UTF-8 ClashMeta YAML document.
    pub raw_yaml: String,
    /// Traffic quota and expiration info extracted from the `Subscription-Userinfo` HTTP header.
    pub user_info: Option<SubscriptionUserInfo>,
}

fn shared_http_client() -> Result<&'static Client, FetchError> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    let res = CLIENT.get_or_init(|| {
        let redirect_policy = Policy::custom(|attempt| {
            if attempt.previous().len() >= MAX_REDIRECTS {
                return attempt.error("too many redirects");
            }
            if let Err(err) = validate_subscription_url(attempt.url().as_str()) {
                return attempt.error(format!("redirect target rejected: {err}"));
            }
            attempt.follow()
        });
        Client::builder()
            .user_agent(CLASH_META_USER_AGENT)
            .timeout(Duration::from_secs(15))
            .redirect(redirect_policy)
            .build()
            .map_err(|e| e.to_string())
    });
    res.as_ref()
        .map_err(|msg| FetchError::ClientInit(msg.clone()))
}

/// Downloads a remote subscription YAML from `url` with an 8 MiB streaming size cap
/// and strict redirect target validation.
pub async fn fetch_subscription(url: &str) -> Result<FetchedSubscription, FetchError> {
    fetch_subscription_with_limit(url, MAX_SUBSCRIPTION_BYTES).await
}

async fn fetch_subscription_with_limit(
    url: &str,
    max_bytes: usize,
) -> Result<FetchedSubscription, FetchError> {
    validate_subscription_url(url).map_err(|e| FetchError::InvalidUrl(e.to_string()))?;

    let client = shared_http_client()?;
    let mut resp = client.get(url).send().await?;
    validate_subscription_url(resp.url().as_str())
        .map_err(|e| FetchError::InvalidUrl(e.to_string()))?;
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
        && len > max_bytes as u64
    {
        return Err(FetchError::TooLarge);
    }

    let initial_cap = resp
        .content_length()
        .map_or(8192, |len| (len as usize).min(max_bytes));
    let mut bytes = Vec::with_capacity(initial_cap);
    while let Some(chunk) = resp.chunk().await? {
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(FetchError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }

    let raw_yaml = String::from_utf8(bytes).map_err(|_| FetchError::InvalidUtf8)?;
    Ok(FetchedSubscription {
        raw_yaml,
        user_info,
    })
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    async fn spawn_mock_http(response: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind local test server");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req_buf = [0u8; 1024];
                let _ = sock.read(&mut req_buf).await;
                let _ = sock.write_all(response.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });
        format!("http://{addr}/sub")
    }

    #[tokio::test]
    async fn streaming_cap_rejects_oversized_chunked_response() {
        let body = "a".repeat(2048);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
            body.len()
        );
        let url = spawn_mock_http(resp).await;
        let err = fetch_subscription_with_limit(&url, 1024)
            .await
            .expect_err("must reject oversized streamed payload");
        assert!(matches!(err, FetchError::TooLarge));
    }

    #[tokio::test]
    async fn redirect_to_disallowed_scheme_is_rejected() {
        let resp =
            "HTTP/1.1 302 Found\r\nLocation: file:///etc/passwd\r\nContent-Length: 0\r\n\r\n"
                .to_owned();
        let url = spawn_mock_http(resp).await;
        let err = fetch_subscription_with_limit(&url, 1024)
            .await
            .expect_err("must reject redirect to non-http scheme");
        assert!(matches!(
            err,
            FetchError::Http(_) | FetchError::Status(302) | FetchError::InvalidUrl(_)
        ));
    }
}
