// src/error.rs
//! Centralized error types for the rust-agent using thiserror.
//!
//! Some error variants are defined for future use and extensibility.

use thiserror::Error;

/// Top-level error type for the agent
#[allow(dead_code)]
#[derive(Error, Debug)]
pub enum AgentError {
    #[error("Agent exceeded maximum iterations ({max}) without reaching a final answer")]
    MaxIterationsExceeded { max: usize },

    #[error("Failed to parse action from LLM response: {0}")]
    ActionParseError(String),

    #[error("Tool execution failed: {0}")]
    ToolError(#[from] ToolError),

    #[error("API error: {0}")]
    ApiError(#[from] ApiError),
}

/// Errors related to API calls (OpenAI, OpenRouter, etc.)
#[allow(dead_code)]
#[derive(Error, Debug)]
pub enum ApiError {
    #[error("HTTP request failed: {0}")]
    HttpRequest(#[from] reqwest::Error),

    #[error("API returned error ({status}): {message}")]
    ApiResponse { status: u16, message: String },

    #[error("Invalid API response format: {0}")]
    InvalidResponse(String),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Rate limited, retry after {retry_after_secs:?} seconds")]
    RateLimited { retry_after_secs: Option<u64> },
}

/// Errors related to tool execution
#[allow(dead_code)]
#[derive(Error, Debug)]
pub enum ToolError {
    #[error("Missing required parameter: {0}")]
    MissingParameter(String),

    #[error("Invalid parameter value for '{param}': {reason}")]
    InvalidParameter { param: String, reason: String },

    #[error("Tool '{0}' not found")]
    NotFound(String),

    #[error("File operation failed: {0}")]
    FileOperation(#[from] FileError),

    #[error("Web search failed: {0}")]
    WebSearch(#[from] WebSearchError),

    #[error("Calculation failed: {0}")]
    Calculation(String),

    #[error("Tool execution error: {0}")]
    Execution(String),
}

/// Errors specific to file operations
#[derive(Error, Debug)]
pub enum FileError {
    #[error("Path validation failed: {0}")]
    PathValidation(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Path '{path}' escapes sandbox directory")]
    SandboxEscape { path: String },

    #[error("Executable files are not allowed: {0}")]
    ExecutableNotAllowed(String),
}

/// Errors specific to web search
#[derive(Error, Debug)]
pub enum WebSearchError {
    #[error("Search limit exceeded: web_search is limited to {limit} use(s) per task")]
    LimitExceeded { limit: usize },

    #[error("Empty search query")]
    EmptyQuery,

    #[error("Query too long (max {max} characters, got {actual})")]
    QueryTooLong { max: usize, actual: usize },

    #[error("No results found for query: {0}")]
    NoResults(String),

    #[error("Search API error: {0}")]
    ApiError(String),
}

/// Result type alias using AgentError
#[allow(dead_code)]
pub type AgentResult<T> = Result<T, AgentError>;

/// Result type alias for tool operations
#[allow(dead_code)]
pub type ToolResult<T> = Result<T, ToolError>;
