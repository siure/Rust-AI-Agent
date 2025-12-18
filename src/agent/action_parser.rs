use anyhow::Error;
use regex::Regex;
use serde_json::Value;

use super::Action;

pub struct ActionParser {
    action_regex: Regex,
    action_input_regex: Regex,
    inline_action_regex: Regex, // Fallback for: Action: tool_name({...})
    final_answer_regex: Regex,
}

impl ActionParser {
    pub fn new() -> Self {
        Self {
            action_regex: Regex::new(r"(?i)^Action:\s*(\w+)\s*$").unwrap(),
            action_input_regex: Regex::new(r"(?i)^Action\s*Input:\s*(\{.*\})\s*$").unwrap(),
            inline_action_regex: Regex::new(r"(?i)^Action:\s*(\w+)\s*\((\{.*\})\)\s*$").unwrap(),
            final_answer_regex: Regex::new(r"(?i)^Final\s*Answer:\s*(.+)$").unwrap(),
        }
    }

    pub fn parse(&self, text: &str) -> Result<Action, Error> {
        let lines = text.lines().map(|l| l.trim()).collect::<Vec<_>>();

        // Check for Final Answer first
        for line in &lines {
            if let Some(caps) = self.final_answer_regex.captures(line) {
                return Ok(Action::FinalAnswer {
                    result: caps[1].to_string(),
                });
            }
        }

        let mut last_action: Option<(String, Value)> = None;

        for i in 0..lines.len() {
            // Try standard two-line format: Action: name \n Action Input: {...}
            if let Some(action_caps) = self.action_regex.captures(lines[i]) {
                if i + 1 < lines.len() {
                    if let Some(input_caps) = self.action_input_regex.captures(lines[i + 1]) {
                        let input_str = &input_caps[1];
                        if let Ok(input_json) = serde_json::from_str::<Value>(input_str) {
                            last_action = Some((action_caps[1].to_string(), input_json));
                            continue;
                        }
                    }
                }
            }

            // Fallback: Try inline format: Action: name({...})
            if let Some(caps) = self.inline_action_regex.captures(lines[i]) {
                let name = caps[1].to_string();
                let input_str = &caps[2];
                if let Ok(input_json) = serde_json::from_str::<Value>(input_str) {
                    last_action = Some((name, input_json));
                }
            }
        }

        if let Some((name, input)) = last_action {
            Ok(Action::ToolCall { name, input })
        } else {
            Ok(Action::FinalAnswer {
                result: text.to_string(),
            })
        }
    }
}
