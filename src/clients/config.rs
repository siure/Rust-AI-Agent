//! Provider configuration for selecting and initializing API clients.
//!
//! Supports OpenAI and OpenRouter providers through environment variables.

use super::{ChatProvider, openai::OpenAIClient, openrouter::OpenRouterClient};
use crate::error::ApiError;
use std::sync::Arc;

#[derive(Debug, Clone)]
pub enum ProviderType {
    OpenAI,
    OpenRouter,
}

#[derive(Debug, Clone)]
pub struct ProviderConfig {
    pub provider: ProviderType,
    pub api_key: String,
}

impl ProviderConfig {
    pub fn from_env() -> Result<Self, ApiError> {
        let provider = std::env::var("PROVIDER")
            .unwrap_or_else(|_| "openai".to_string())
            .to_lowercase();

        let provider_type = match provider.as_str() {
            "openai" => ProviderType::OpenAI,
            "openrouter" => ProviderType::OpenRouter,
            _ => return Err(ApiError::Config(format!("Invalid PROVIDER: {}", provider))),
        };

        let api_key = std::env::var("API_KEY")
            .map_err(|_| ApiError::Config("API_KEY not set".to_string()))?;

        Ok(Self {
            provider: provider_type,
            api_key,
        })
    }

    pub fn create_client(&self) -> Arc<dyn ChatProvider> {
        match self.provider {
            ProviderType::OpenAI => Arc::new(OpenAIClient::new(
                self.api_key.clone(),
                "https://api.openai.com/v1".to_string(),
            )),
            ProviderType::OpenRouter => Arc::new(OpenRouterClient::new(
                self.api_key.clone(),
                "https://openrouter.ai/api/v1".to_string(),
            )),
        }
    }
}
