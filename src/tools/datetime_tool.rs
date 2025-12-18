// src/tools/datetime_tool.rs
use super::Tool;
use super::result::ToolOutput;
use super::schema::{DateTimeInput, schema_to_json};
use async_trait::async_trait;
use chrono::Local;
use serde_json::Value;
use std::time::Instant;

pub struct DateTimeTool;

#[async_trait]
impl Tool for DateTimeTool {
    fn name(&self) -> &str {
        "datetime"
    }

    fn description(&self) -> &str {
        "Gets the current local time in the format YYYY-MM-DD HH:MM:SS +HH:MM. Input: {}"
    }

    fn schema(&self) -> Value {
        schema_to_json::<DateTimeInput>()
    }

    async fn execute(&self, _args: Value) -> anyhow::Result<ToolOutput> {
        let start = Instant::now();

        let local_time = Local::now();
        let formatted_time = local_time.format("%Y-%m-%d %H:%M:%S %:z").to_string();

        Ok(ToolOutput::text(
            self.name(),
            formatted_time,
            start.elapsed(),
        ))
    }
}
