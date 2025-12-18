// src/tools/calculator_tool.rs
use super::Tool;
use super::result::ToolOutput;
use super::schema::{CalculatorInput, schema_to_json};
use crate::error::ToolError;
use async_trait::async_trait;
use serde_json::Value;
use std::time::Instant;

pub struct CalculatorTool;

#[async_trait]
impl Tool for CalculatorTool {
    fn name(&self) -> &str {
        "calculator"
    }

    fn description(&self) -> &str {
        "Evaluate mathematical expressions. Input: {\"expression\": \"2+2\"}"
    }

    fn schema(&self) -> Value {
        schema_to_json::<CalculatorInput>()
    }

    async fn execute(&self, args: Value) -> anyhow::Result<ToolOutput> {
        let start = Instant::now();

        let expr = args["expression"]
            .as_str()
            .ok_or_else(|| ToolError::MissingParameter("expression".to_string()))?;

        let result = meval::eval_str(expr).map_err(|e| ToolError::Calculation(e.to_string()))?;

        Ok(ToolOutput::text(
            self.name(),
            result.to_string(),
            start.elapsed(),
        ))
    }
}
