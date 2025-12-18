// src/clients/provider_trait.rs
use async_trait::async_trait;
use futures::Stream;
use serde::{Deserialize, Serialize};
use std::pin::Pin;

// Re-export ApiError from the centralized error module
pub use crate::error::ApiError;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct ProviderPreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignore: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_fallbacks: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_parameters: Option<bool>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Message {
    pub role: String,
    pub content: String,
}

/// Type alias for streaming response
pub type StreamResponse = Pin<Box<dyn Stream<Item = Result<String, ApiError>> + Send>>;

#[async_trait]
pub trait ChatProvider: Send + Sync {
    /// Non-streaming chat completion
    async fn chat_completion(
        &self,
        model: &str,
        messages: Vec<Message>,
        provider_preferences: Option<&ProviderPreferences>,
    ) -> Result<String, ApiError>;

    /// Streaming chat completion - returns a stream of text chunks
    /// Default implementation falls back to non-streaming
    async fn chat_completion_stream(
        &self,
        model: &str,
        messages: Vec<Message>,
        provider_preferences: Option<&ProviderPreferences>,
    ) -> Result<StreamResponse, ApiError> {
        // Default: fall back to non-streaming and return as single chunk
        let response = self
            .chat_completion(model, messages, provider_preferences)
            .await?;
        Ok(Box::pin(futures::stream::once(async move { Ok(response) })))
    }

    /// Check if this provider supports streaming
    fn supports_streaming(&self) -> bool {
        false
    }
}
