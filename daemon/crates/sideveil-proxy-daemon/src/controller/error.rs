//! Typed controller errors mapped to generated JSON-RPC 2.0 wire error codes.

use std::io;
use std::path::PathBuf;

use proxy_core::config_gen::ConfigGenError;
use proxy_core::rpc::error_codes;
use proxy_core::state::StateError;
use proxy_core::subscription::SubscriptionError;
use thiserror::Error;

use crate::fetcher::FetchError;
use crate::mihomo_api::MihomoApiError;

/// Convenience result alias for controller operations.
pub(super) type ControllerResult<T> = Result<T, ControllerError>;

/// Typed domain and transport errors returned by `ProxyController` operations.
///
/// Every variant maps deterministically to a shared wire error code in
/// [`proxy_core::rpc::error_codes`] while preserving human-readable diagnostics.
#[derive(Debug, Error)]
pub(super) enum ControllerError {
    /// Requested JSON-RPC method name is not registered by this plugin backend.
    #[error("unknown method: {0}")]
    MethodNotFound(String),

    /// Caller supplied malformed JSON-RPC parameters or failed input validation.
    #[error("{0}")]
    InvalidParams(String),

    /// Subscription YAML failed structural or schema validation.
    #[error("{0}")]
    InvalidSubscription(#[from] SubscriptionError),

    /// Target subscription ID does not exist in persisted state.
    #[error("subscription not found")]
    SubscriptionNotFound,

    /// Target subscription was concurrently deleted while a refresh was in flight.
    #[error("subscription removed during refresh")]
    SubscriptionRemovedDuringRefresh,

    /// Remote refresh was requested for a subscription imported from local YAML.
    #[error("local YAML subscription has no remote URL")]
    NoRemoteSubscriptionUrl,

    /// Remote HTTP subscription fetch failed.
    #[error("{0}")]
    SubscriptionFetch(#[from] FetchError),

    /// Operation requires an active subscription, but none is currently selected.
    #[error("no active subscription selected")]
    NoActiveSubscription,

    /// Bundled Mihomo binary could not be found at the configured path.
    #[error("mihomo binary not found at {}", .0.display())]
    CoreBinaryMissing(PathBuf),

    /// Live-only operation was invoked while the Mihomo core is stopped.
    #[error("proxy core is not running")]
    CoreNotRunning,

    /// Spawning the Mihomo child process failed.
    #[error("failed to spawn mihomo: {0}")]
    CoreSpawn(#[source] io::Error),

    /// Mihomo external controller did not respond before the startup readiness deadline.
    #[error(
        "mihomo external controller did not become ready within 12s{}",
        format_stderr_suffix(.stderr_tail)
    )]
    CoreNotReady {
        /// Bounded recent stderr captured from the Mihomo child process, if any.
        stderr_tail: String,
    },

    /// Android TUN interface setup, iptables/ip-rule apply, or post-TUN canary failed.
    #[error("TUN activation failed and rolled back cleanly: {0}")]
    TunActivationFailed(String),

    /// Mihomo core update check, download, verification, or rollback failed.
    #[error("{0}")]
    CoreUpdate(String),

    /// Runtime Mihomo configuration synthesis failed.
    #[error("{0}")]
    ConfigGen(#[from] ConfigGenError),

    /// Local Mihomo External Controller REST API call failed.
    #[error("{0}")]
    MihomoApi(#[from] MihomoApiError),

    /// Atomic state or subscription YAML persistence failed.
    #[error("{0}")]
    StateIo(#[from] StateError),

    /// Runtime directory creation or general filesystem I/O failed.
    #[error("{0}")]
    Io(#[from] io::Error),

    /// Reading ephemeral secret bytes from `/dev/urandom` failed.
    #[error("failed to read OS CSPRNG (/dev/urandom): {0}")]
    Csprng(#[source] io::Error),
}

impl ControllerError {
    /// Returns the shared JSON-RPC 2.0 error code from [`proxy_core::rpc::error_codes`].
    pub(super) const fn rpc_code(&self) -> i32 {
        match self {
            Self::MethodNotFound(_) => error_codes::METHOD_NOT_FOUND,
            Self::InvalidParams(_) | Self::NoRemoteSubscriptionUrl => error_codes::INVALID_PARAMS,
            Self::InvalidSubscription(_) | Self::ConfigGen(_) => error_codes::SUBSCRIPTION_INVALID,
            Self::SubscriptionNotFound | Self::SubscriptionRemovedDuringRefresh => {
                error_codes::SUBSCRIPTION_NOT_FOUND
            }
            Self::SubscriptionFetch(_) => error_codes::SUBSCRIPTION_FETCH_FAILED,
            Self::NoActiveSubscription => error_codes::NO_ACTIVE_SUBSCRIPTION,
            Self::CoreBinaryMissing(_) => error_codes::CORE_UNAVAILABLE,
            Self::CoreNotRunning => error_codes::CORE_NOT_RUNNING,
            Self::CoreSpawn(_) | Self::CoreNotReady { .. } | Self::TunActivationFailed(_) => {
                error_codes::CORE_START_FAILED
            }
            Self::MihomoApi(_) => error_codes::MIHOMO_API_ERROR,
            Self::StateIo(_) => error_codes::STATE_IO_ERROR,
            Self::CoreUpdate(_) | Self::Io(_) | Self::Csprng(_) => error_codes::INTERNAL_ERROR,
        }
    }
}

fn format_stderr_suffix(tail: &str) -> String {
    if tail.is_empty() {
        String::new()
    } else {
        format!("; stderr: {tail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpc_codes_and_messages_align_with_shared_contract() {
        assert_eq!(
            ControllerError::MethodNotFound("x.y".to_owned()).rpc_code(),
            error_codes::METHOD_NOT_FOUND
        );
        assert_eq!(
            ControllerError::InvalidParams("bad".to_owned()).rpc_code(),
            error_codes::INVALID_PARAMS
        );
        assert_eq!(
            ControllerError::SubscriptionNotFound.rpc_code(),
            error_codes::SUBSCRIPTION_NOT_FOUND
        );
        assert_eq!(
            ControllerError::NoActiveSubscription.rpc_code(),
            error_codes::NO_ACTIVE_SUBSCRIPTION
        );
        assert_eq!(
            ControllerError::CoreBinaryMissing(PathBuf::from("/bin/mihomo")).rpc_code(),
            error_codes::CORE_UNAVAILABLE
        );
        assert_eq!(
            ControllerError::CoreNotRunning.rpc_code(),
            error_codes::CORE_NOT_RUNNING
        );
        let not_ready = ControllerError::CoreNotReady {
            stderr_tail: "bind failed".to_owned(),
        };
        assert_eq!(not_ready.rpc_code(), error_codes::CORE_START_FAILED);
        assert!(not_ready.to_string().contains("bind failed"));
        let quiet = ControllerError::CoreNotReady {
            stderr_tail: String::new(),
        };
        assert_eq!(
            quiet.to_string(),
            "mihomo external controller did not become ready within 12s"
        );
    }
}
