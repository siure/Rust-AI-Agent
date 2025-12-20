use super::{ApiError, ChatProvider, Message, ProviderPreferences, StreamResponse};
use crate::http::http_client;
use crate::retry::{RetryConfig, retry_with_backoff};
use async_trait::async_trait;
use futures::StreamExt;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Debug)]
struct ChatRequest {
    model: String,
    messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<ProviderPreferences>,
}

#[derive(Deserialize, Debug)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize, Debug)]
struct Choice {
    message: Option<Message>,
    delta: Option<Delta>,
}

#[derive(Deserialize, Debug)]
struct Delta {
    content: Option<String>,
}

pub struct OpenRouterClient {
    api_key: String,
    base_url: String,
    retry_config: RetryConfig,
}

impl OpenRouterClient {
    pub fn new(api_key: String, base_url: String) -> Self {
        Self {
            api_key,
            base_url,
            retry_config: RetryConfig::default(),
        }
    }

    #[allow(dead_code)]
    pub fn with_retry_config(mut self, config: RetryConfig) -> Self {
        self.retry_config = config;
        self
    }

    async fn do_request(
        &self,
        model: &str,
        messages: Vec<Message>,
        stream: bool,
        provider_prefs: Option<&ProviderPreferences>,
    ) -> Result<reqwest::Response, ApiError> {
        let request_body = ChatRequest {
            model: model.to_string(),
            messages,
            stream: Some(stream),
            provider: provider_prefs.cloned(),
        };

        let response = http_client()
            .post(format!("{}/chat/completions", self.base_url))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&request_body)
            .send()
            .await?;

        let status = response.status();
        if !status.is_success() {
            let error_text = response.text().await.unwrap_or_default();

            if status.as_u16() == 429 {
                return Err(ApiError::RateLimited {
                    retry_after_secs: None,
                });
            }

            return Err(ApiError::ApiResponse {
                status: status.as_u16(),
                message: error_text,
            });
        }

        Ok(response)
    }
}

#[async_trait]
impl ChatProvider for OpenRouterClient {
    async fn chat_completion(
        &self,
        model: &str,
        messages: Vec<Message>,
        provider_preferences: Option<&ProviderPreferences>,
    ) -> Result<String, ApiError> {
        let model = model.to_string();
        let messages_clone = messages.clone();
        let prefs_clone = provider_preferences.cloned();

        retry_with_backoff(&self.retry_config, || async {
            let response = self
                .do_request(&model, messages_clone.clone(), false, prefs_clone.as_ref())
                .await?;

            let chat_response: ChatResponse = response.json().await.map_err(|e| {
                ApiError::InvalidResponse(format!("Failed to parse response: {}", e))
            })?;

            chat_response
                .choices
                .first()
                .and_then(|c| c.message.as_ref())
                .map(|m| m.content.clone())
                .ok_or_else(|| ApiError::InvalidResponse("No choices in response".to_string()))
        })
        .await
    }

    async fn chat_completion_stream(
        &self,
        model: &str,
        messages: Vec<Message>,
        provider_preferences: Option<&ProviderPreferences>,
    ) -> Result<StreamResponse, ApiError> {
        let response = self
            .do_request(model, messages, true, provider_preferences)
            .await?;

        let stream = response.bytes_stream().filter_map(|result| async move {
            match result {
                Ok(bytes) => {
                    let text = String::from_utf8_lossy(&bytes);
                    let mut content = String::new();

                    for line in text.lines() {
                        if let Some(data) = line.strip_prefix("data: ") {
                            if data == "[DONE]" {
                                continue;
                            }

                            #[allow(clippy::collapsible_if)]
                            if let Ok(chunk) = serde_json::from_str::<ChatResponse>(data) {
                                if let Some(text) = chunk
                                    .choices
                                    .first()
                                    .and_then(|c| c.delta.as_ref())
                                    .and_then(|d| d.content.as_ref())
                                {
                                    content.push_str(text);
                                }
                            }
                        }
                    }

                    if content.is_empty() {
                        None
                    } else {
                        Some(Ok(content))
                    }
                }
                Err(e) => Some(Err(ApiError::HttpRequest(e))),
            }
        });

        Ok(Box::pin(stream))
    }

    fn supports_streaming(&self) -> bool {
        true
    }
}
