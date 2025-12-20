use anyhow::Error;
use regex::Regex;
use serde_json::Value;

use super::Action;

pub struct ActionParser {
    action_regex: Regex,
    action_input_regex: Regex,
    inline_action_regex: Regex,
    final_answer_regex: Regex,
}

impl ActionParser {
    pub fn new() -> Self {
        Self {
            // Match "Action: tool_name" anywhere in a line
            action_regex: Regex::new(r"(?i)Action:\s*(\w+)").unwrap(),
            // Match "Action Input: {...}" anywhere in a line
            action_input_regex: Regex::new(r"(?i)Action\s*Input:\s*(\{.*\})").unwrap(),
            // Match "Action: tool_name({...})" anywhere in a line
            inline_action_regex: Regex::new(r"(?i)Action:\s*(\w+)\s*\((\{.*\})\)").unwrap(),
            // Match "Final Answer: content" anywhere in a line
            final_answer_regex: Regex::new(r"(?i)Final\s*Answer:\s*(.+)$").unwrap(),
        }
    }

    pub fn parse(&self, text: &str) -> Result<Action, Error> {
        let lines = text.lines().map(|l| l.trim()).collect::<Vec<_>>();

        // Check for Final Answer first (anywhere in the text)
        for line in &lines {
            if let Some(caps) = self.final_answer_regex.captures(line) {
                return Ok(Action::FinalAnswer {
                    result: caps[1].to_string(),
                });
            }
        }

        let mut last_action: Option<(String, Value)> = None;

        // Iterate through lines to find Action and Action Input
        for i in 0..lines.len() {
            let line = lines[i];

            // 1. Check for inline format: Action: name({...})
            if let Some(caps) = self.inline_action_regex.captures(line) {
                let name = caps[1].to_string();
                let input_str = &caps[2];
                if let Ok(input_json) = serde_json::from_str::<Value>(input_str) {
                    last_action = Some((name, input_json));
                    continue;
                }
            }

            // 2. Check for "Action:" and "Action Input:" on the SAME line
            if let Some(action_caps) = self.action_regex.captures(line) {
                if let Some(input_caps) = self.action_input_regex.captures(line) {
                    if let Ok(input_json) = serde_json::from_str::<Value>(&input_caps[1]) {
                        last_action = Some((action_caps[1].to_string(), input_json));
                        continue;
                    }
                }
            }

            // 3. Try standard two-line format: Action: name \n Action Input: {...}
            if let Some(action_caps) = self.action_regex.captures(line) {
                // Look ahead for Action Input in the same line or subsequent lines
                for j in i..lines.len() {
                    if let Some(input_caps) = self.action_input_regex.captures(lines[j]) {
                        if let Ok(input_json) = serde_json::from_str::<Value>(&input_caps[1]) {
                            last_action = Some((action_caps[1].to_string(), input_json));
                            break;
                        }
                    }
                }
            }
        }

        if let Some((name, input)) = last_action {
            Ok(Action::ToolCall { name, input })
        } else {
            // If no action found, treat the whole response as the final answer
            // This happens when the AI ignores the format entirely
            Ok(Action::FinalAnswer {
                result: text.to_string(),
            })
        }
    }
}
