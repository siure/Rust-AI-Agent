// src/retry.rs
//! Retry logic with exponential backoff for API calls.

use crate::error::ApiError;
use std::time::Duration;
use tokio::time::sleep;

/// Configuration for retry behavior
#[derive(Debug, Clone)]
pub struct RetryConfig {
    /// Maximum number of retry attempts
    pub max_retries: u32,
    /// Initial delay between retries
    pub base_delay: Duration,
    /// Maximum delay between retries
    pub max_delay: Duration,
    /// Whether to add random jitter to delays
    pub jitter: bool,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_retries: 3,
            base_delay: Duration::from_millis(500),
            max_delay: Duration::from_secs(30),
            jitter: true,
        }
    }
}

impl RetryConfig {
    /// Create a config with no retries (for testing or when retries are unwanted)
    pub fn no_retry() -> Self {
        Self {
            max_retries: 0,
            ..Default::default()
        }
    }

    /// Create a config optimized for rate limiting scenarios
    pub fn rate_limit_aware() -> Self {
        Self {
            max_retries: 5,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(60),
            jitter: true,
        }
    }
}

/// Determines if an error is retryable
pub fn is_retryable_error(error: &ApiError) -> bool {
    match error {
        // Network errors are usually transient
        ApiError::HttpRequest(e) => e.is_timeout() || e.is_connect() || e.is_request(),
        // Rate limiting should be retried
        ApiError::RateLimited { .. } => true,
        // Server errors (5xx) are often transient
        ApiError::ApiResponse { status, .. } => *status >= 500 || *status == 429,
        // Config and response format errors are not retryable
        ApiError::Config(_) | ApiError::InvalidResponse(_) => false,
    }
}

/// Calculate delay for a given attempt using exponential backoff
fn calculate_delay(config: &RetryConfig, attempt: u32) -> Duration {
    let exponential_delay = config
        .base_delay
        .saturating_mul(2u32.saturating_pow(attempt));
    let capped_delay = exponential_delay.min(config.max_delay);

    if config.jitter {
        // Add up to 25% jitter
        let jitter_range = capped_delay.as_millis() as u64 / 4;
        let jitter = if jitter_range > 0 {
            // Simple pseudo-random based on current time
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as u64;
            Duration::from_millis(now % jitter_range)
        } else {
            Duration::ZERO
        };
        capped_delay + jitter
    } else {
        capped_delay
    }
}

/// Execute an async operation with exponential backoff retry
///
/// # Type Parameters
/// * `F` - Factory function that creates the future for each attempt
/// * `Fut` - The future type returned by F
/// * `T` - Success type
///
/// # Example
/// ```ignore
/// let result = retry_with_backoff(
///     &RetryConfig::default(),
///     || async { api_call().await }
/// ).await;
/// ```
pub async fn retry_with_backoff<F, Fut, T>(
    config: &RetryConfig,
    mut operation: F,
) -> Result<T, ApiError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, ApiError>>,
{
    let mut last_error: Option<ApiError> = None;

    for attempt in 0..=config.max_retries {
        match operation().await {
            Ok(result) => return Ok(result),
            Err(error) => {
                // Check if we should retry
                if attempt < config.max_retries && is_retryable_error(&error) {
                    let delay = calculate_delay(config, attempt);

                    // Log retry attempt
                    eprintln!(
                        "⚠️  API call failed (attempt {}/{}): {}. Retrying in {:?}...",
                        attempt + 1,
                        config.max_retries + 1,
                        error,
                        delay
                    );

                    sleep(delay).await;
                    last_error = Some(error);
                } else {
                    // Not retryable or exhausted retries
                    return Err(error);
                }
            }
        }
    }

    // Should not reach here, but return last error if we do
    Err(last_error.unwrap_or_else(|| ApiError::Config("Retry logic error".to_string())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_exponential_delay() {
        let config = RetryConfig {
            base_delay: Duration::from_millis(100),
            max_delay: Duration::from_secs(10),
            jitter: false,
            ..Default::default()
        };

        assert_eq!(calculate_delay(&config, 0), Duration::from_millis(100));
        assert_eq!(calculate_delay(&config, 1), Duration::from_millis(200));
        assert_eq!(calculate_delay(&config, 2), Duration::from_millis(400));
        assert_eq!(calculate_delay(&config, 3), Duration::from_millis(800));
    }

    #[test]
    fn test_delay_capping() {
        let config = RetryConfig {
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(5),
            jitter: false,
            ..Default::default()
        };

        // 2^10 = 1024 seconds, should be capped to 5
        assert_eq!(calculate_delay(&config, 10), Duration::from_secs(5));
    }

    #[test]
    fn test_retryable_errors() {
        assert!(is_retryable_error(&ApiError::RateLimited {
            retry_after_secs: Some(5)
        }));
        assert!(is_retryable_error(&ApiError::ApiResponse {
            status: 500,
            message: "".to_string()
        }));
        assert!(is_retryable_error(&ApiError::ApiResponse {
            status: 429,
            message: "".to_string()
        }));
        assert!(!is_retryable_error(&ApiError::Config("test".to_string())));
        assert!(!is_retryable_error(&ApiError::InvalidResponse(
            "test".to_string()
        )));
        assert!(!is_retryable_error(&ApiError::ApiResponse {
            status: 400,
            message: "".to_string()
        }));
    }
}
