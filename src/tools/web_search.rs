//! Web search tool using the Serper.dev API.
//!
//! Note: This tool is limited to one use per agent session
//! to conserve API credits.

use super::Tool;
use super::result::ToolOutput;
use super::schema::{WebSearchInput, schema_to_json};
use crate::error::{ToolError, WebSearchError};
use crate::http::http_client;
use async_trait::async_trait;
use reqwest::header;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// WebSearchTool with a one-time use limit to conserve API credits
pub struct WebSearchTool {
    api_key: String,
    /// Flag to track if the tool has been used, to limit to one use per session to reduce API credits usage
    used: Arc<AtomicBool>,
}

impl Clone for WebSearchTool {
    fn clone(&self) -> Self {
        Self {
            api_key: self.api_key.clone(),
            used: Arc::clone(&self.used),
        }
    }
}

impl WebSearchTool {
    /// Create a new WebSearchTool. Returns an error if SERPER_API_KEY is not set.
    pub fn try_new() -> Result<Self, String> {
        let api_key = std::env::var("SERPER_API_KEY").map_err(|_| {
            "SERPER_API_KEY environment variable is not set. Web search will be unavailable."
                .to_string()
        })?;

        Ok(Self {
            api_key,
            used: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Create a new WebSearchTool, panicking if API key is missing.
    /// Prefer `try_new()` for graceful error handling.
    pub fn new() -> Self {
        Self::try_new().expect("SERPER_API_KEY environment variable must be set")
    }

    async fn search_serper(&self, query: &str) -> Result<Vec<SearchResult>, WebSearchError> {
        let mut headers = header::HeaderMap::new();
        headers.insert(
            "X-API-KEY",
            self.api_key
                .parse()
                .map_err(|_| WebSearchError::ApiError("Invalid API key format".to_string()))?,
        );
        headers.insert(header::CONTENT_TYPE, "application/json".parse().unwrap());

        let request_body = SerperRequest {
            q: query.to_string(),
        };

        let response = http_client()
            .post("https://google.serper.dev/search")
            .headers(headers)
            .json(&request_body)
            .send()
            .await
            .map_err(|e| WebSearchError::ApiError(format!("Request failed: {}", e)))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(WebSearchError::ApiError(format!(
                "Serper API error ({}): {}",
                status, body
            )));
        }

        let serper_response: SerperResponse = response
            .json()
            .await
            .map_err(|e| WebSearchError::ApiError(format!("Failed to parse response: {}", e)))?;

        let mut results = Vec::new();

        if let Some(organic) = serper_response.organic {
            for item in organic.into_iter().take(10) {
                results.push(SearchResult {
                    title: item.title,
                    url: item.link,
                    snippet: item.snippet.unwrap_or_default(),
                    date: item.date,
                });
            }
        }

        if results.is_empty() && serper_response.answer_box.is_some() {
            let answer_box = serper_response.answer_box.unwrap();
            results.push(SearchResult {
                title: answer_box.title.unwrap_or_else(|| "Answer".to_string()),
                url: answer_box.link.unwrap_or_default(),
                snippet: answer_box.answer.or(answer_box.snippet).unwrap_or_default(),
                date: None,
            });
        }

        if results.is_empty() {
            return Err(WebSearchError::NoResults(query.to_string()));
        }

        Ok(results)
    }
}

#[derive(Serialize)]
struct SerperRequest {
    q: String,
}

#[derive(Debug, Deserialize)]
struct SerperResponse {
    organic: Option<Vec<OrganicResult>>,
    #[serde(rename = "answerBox")]
    answer_box: Option<AnswerBox>,
}

#[derive(Debug, Deserialize)]
struct OrganicResult {
    title: String,
    link: String,
    snippet: Option<String>,
    date: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AnswerBox {
    title: Option<String>,
    link: Option<String>,
    answer: Option<String>,
    snippet: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SearchResult {
    title: String,
    url: String,
    snippet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    date: Option<String>,
}

#[async_trait]
impl Tool for WebSearchTool {
    fn name(&self) -> &str {
        "web_search"
    }

    fn description(&self) -> &str {
        "Search Google for current information (LIMITED TO 1 USE). Make your query specific and comprehensive! Input: {\"query\": \"your search terms\"}"
    }

    fn schema(&self) -> Value {
        schema_to_json::<WebSearchInput>()
    }

    fn reset(&self) {
        self.used.store(false, Ordering::SeqCst);
    }

    async fn execute(&self, params: Value) -> anyhow::Result<ToolOutput> {
        let start = Instant::now();

        // Check if the tool has already been used
        if self.used.swap(true, Ordering::SeqCst) {
            let err = WebSearchError::LimitExceeded { limit: 1 };
            return Err(ToolError::WebSearch(err).into());
        }

        let query = params["query"]
            .as_str()
            .ok_or_else(|| ToolError::MissingParameter("query".to_string()))?;

        // Input validation
        if query.trim().is_empty() {
            self.used.store(false, Ordering::SeqCst);
            let err = WebSearchError::EmptyQuery;
            return Err(ToolError::WebSearch(err).into());
        }

        const MAX_QUERY_LEN: usize = 200;
        if query.len() > MAX_QUERY_LEN {
            self.used.store(false, Ordering::SeqCst);
            let err = WebSearchError::QueryTooLong {
                max: MAX_QUERY_LEN,
                actual: query.len(),
            };
            return Err(ToolError::WebSearch(err).into());
        }

        println!("[Search] Query: {}", query);

        match self.search_serper(query).await {
            Ok(results) => {
                let json_value = serde_json::to_value(&results)
                    .map_err(|e| ToolError::Execution(format!("Failed to serialize: {}", e)))?;

                Ok(ToolOutput::json(self.name(), json_value, start.elapsed()))
            }
            Err(e) => {
                self.used.store(false, Ordering::SeqCst);
                Err(ToolError::WebSearch(e).into())
            }
        }
    }
}

impl Default for WebSearchTool {
    fn default() -> Self {
        Self::new()
    }
}
