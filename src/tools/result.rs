//! Structured tool result types for better error handling and output formatting.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The result of a tool execution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolOutput {
    /// Name of the tool that was executed
    pub tool_name: String,
    /// The result of the execution
    pub result: ToolResult,
    /// How long the tool took to execute
    #[serde(with = "duration_serde")]
    pub duration: Duration,
}

impl ToolOutput {
    /// Create a successful text result
    pub fn text(tool_name: impl Into<String>, content: String, duration: Duration) -> Self {
        Self {
            tool_name: tool_name.into(),
            result: ToolResult::Text(content),
            duration,
        }
    }

    /// Create a successful JSON result
    pub fn json(tool_name: impl Into<String>, data: serde_json::Value, duration: Duration) -> Self {
        Self {
            tool_name: tool_name.into(),
            result: ToolResult::Json(data),
            duration,
        }
    }

    /// Create a file operation result
    pub fn file(
        tool_name: impl Into<String>,
        path: String,
        operation: String,
        content: Option<String>,
        duration: Duration,
    ) -> Self {
        Self {
            tool_name: tool_name.into(),
            result: ToolResult::File(FileResult {
                path,
                operation,
                content,
            }),
            duration,
        }
    }

    /// Format the result as a string for the LLM
    pub fn format_for_llm(&self) -> String {
        match &self.result {
            ToolResult::Text(text) => text.clone(),
            ToolResult::Json(data) => {
                serde_json::to_string_pretty(data).unwrap_or_else(|_| data.to_string())
            }
            ToolResult::File(file_result) => {
                if let Some(content) = &file_result.content {
                    format!(
                        "File operation '{}' on '{}' completed.\nContent:\n{}",
                        file_result.operation, file_result.path, content
                    )
                } else {
                    format!(
                        "File operation '{}' on '{}' completed successfully.",
                        file_result.operation, file_result.path
                    )
                }
            }
            ToolResult::Empty => "Operation completed successfully.".to_string(),
        }
    }
}

/// Structured result variants
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToolResult {
    /// Plain text result
    Text(String),
    /// Structured JSON data
    Json(serde_json::Value),
    /// File operation result
    File(FileResult),
    /// No output (operation succeeded but nothing to return)
    Empty,
}

/// Result of a file operation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileResult {
    /// Path that was operated on
    pub path: String,
    /// Operation that was performed
    pub operation: String,
    /// Content (for read operations or confirmation messages)
    pub content: Option<String>,
}

/// Custom serialization for Duration
mod duration_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::time::Duration;

    pub fn serialize<S>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        duration.as_millis().serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Duration, D::Error>
    where
        D: Deserializer<'de>,
    {
        let millis = u64::deserialize(deserializer)?;
        Ok(Duration::from_millis(millis))
    }
}
