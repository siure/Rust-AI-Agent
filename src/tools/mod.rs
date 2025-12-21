//! Tool definitions and trait for the agent.

mod calculator_tool;
mod datetime_tool;
mod file_ops_tool;
pub mod result;
pub mod schema;
mod web_search;

use async_trait::async_trait;
use result::ToolOutput;
use serde_json::Value;

pub use calculator_tool::CalculatorTool;
pub use datetime_tool::DateTimeTool;
pub use file_ops_tool::FileTool;
pub use web_search::WebSearchTool;

/// Trait for tools that the agent can use
#[async_trait]
pub trait Tool: Send + Sync {
    /// Unique name of the tool
    fn name(&self) -> &str;

    /// Human-readable description of what the tool does
    fn description(&self) -> &str;

    /// JSON Schema for the tool's input parameters
    fn schema(&self) -> Value {
        // Default implementation returns empty object schema
        serde_json::json!({
            "type": "object",
            "properties": {}
        })
    }

    /// Reset tool state for a new goal/question (e.g., usage counters)
    /// Default implementation does nothing.
    fn reset(&self) {}

    /// Execute the tool with the given parameters
    /// Returns structured output with metadata
    async fn execute(&self, args: Value) -> anyhow::Result<ToolOutput>;
}
