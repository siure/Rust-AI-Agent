// src/tools/schema.rs
//! JSON Schema definitions for tool inputs using schemars.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Input schema for the calculator tool
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CalculatorInput {
    /// Mathematical expression to evaluate (e.g., "2 + 2 * 3")
    pub expression: String,
}

/// Input schema for file operations tool
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FileOperationInput {
    /// Operation to perform: "read", "write", "append", or "list"
    pub operation: FileOperation,
    /// Relative path to the file or directory
    pub path: String,
    /// Content to write (required for "write" and "append" operations)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

/// File operation type
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FileOperation {
    Read,
    Write,
    Append,
    List,
}

/// Input schema for web search tool
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WebSearchInput {
    /// Search query (max 200 characters)
    pub query: String,
}

/// Input schema for datetime tool
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DateTimeInput {
    // No parameters required - empty object accepted
}

/// Helper to generate schema JSON string for a type
pub fn schema_to_json<T: JsonSchema>() -> serde_json::Value {
    let schema = schemars::schema_for!(T);
    serde_json::to_value(schema).unwrap_or_default()
}
