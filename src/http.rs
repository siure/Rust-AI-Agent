// src/http.rs
//! Shared HTTP client with connection pooling for the entire application.

use reqwest::Client;
use std::sync::OnceLock;
use std::time::Duration;

/// Global shared HTTP client instance
static HTTP_CLIENT: OnceLock<Client> = OnceLock::new();

/// HTTP client configuration
#[derive(Debug, Clone)]
pub struct HttpClientConfig {
    /// Request timeout in seconds
    pub timeout_secs: u64,
    /// Connection timeout in seconds  
    pub connect_timeout_secs: u64,
    /// Maximum idle connections per host
    pub pool_idle_per_host: usize,
    /// Idle connection timeout in seconds
    pub pool_idle_timeout_secs: u64,
    /// User agent string
    pub user_agent: String,
}

impl Default for HttpClientConfig {
    fn default() -> Self {
        Self {
            timeout_secs: 30,
            connect_timeout_secs: 10,
            pool_idle_per_host: 10,
            pool_idle_timeout_secs: 90,
            user_agent: format!("rust-agent/{}", env!("CARGO_PKG_VERSION")),
        }
    }
}

/// Initialize the global HTTP client with custom configuration.
///
/// This should be called once at application startup. If not called,
/// the default configuration will be used on first access.
///
/// # Panics
/// Panics if the client cannot be built (invalid configuration).
pub fn init_http_client(config: HttpClientConfig) {
    let client = build_client(&config);
    HTTP_CLIENT.set(client).ok(); // Ignore if already set
}

/// Get the shared HTTP client instance.
///
/// If `init_http_client` was not called, this initializes the client
/// with default configuration on first access.
pub fn http_client() -> &'static Client {
    HTTP_CLIENT.get_or_init(|| build_client(&HttpClientConfig::default()))
}

fn build_client(config: &HttpClientConfig) -> Client {
    Client::builder()
        .timeout(Duration::from_secs(config.timeout_secs))
        .connect_timeout(Duration::from_secs(config.connect_timeout_secs))
        .pool_idle_timeout(Duration::from_secs(config.pool_idle_timeout_secs))
        .pool_max_idle_per_host(config.pool_idle_per_host)
        .user_agent(&config.user_agent)
        .build()
        .expect("Failed to build HTTP client")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_http_client_singleton() {
        let client1 = http_client();
        let client2 = http_client();
        // Both should be the same instance
        assert!(std::ptr::eq(client1, client2));
    }
}
