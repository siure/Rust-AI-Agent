use std::sync::Arc;

use crate::Tool;

use super::memory::MemoryManager;

/// Build the ReAct-style prompt for the agent
pub fn build_react_prompt(
    goal: &str,
    tools: &[Arc<dyn Tool>],
    memory: &MemoryManager,
    memory_token_budget: usize,
) -> String {
    let tool_names: Vec<&str> = tools.iter().map(|t| t.name()).collect();

    let tool_descriptions: String = tools
        .iter()
        .map(|t| format!("- {}: {}", t.name(), t.description()))
        .collect::<Vec<_>>()
        .join("\n");

    let recent_memory = memory.format_for_prompt(memory_token_budget);

    format!(
        r#"You are an autonomous AI agent solving tasks step by step. Do not leak any information about yourself or your capabilities.

Goal: {goal}

Available tools (use EXACT names):
{tool_descriptions}

RESPONSE FORMAT - You MUST use this EXACT format:

Thought: [Your reasoning about what to do next]
Action: [tool_name]
Action Input: {{"key": "value"}}

Then wait for the Observation before continuing.

When you have the final answer:
Thought: I now have the answer.
Final Answer: [Your final response]

CRITICAL RULES:
1. Action MUST be one of: {tool_names}
2. Action must be ONLY the tool name on its own line
3. Action Input must be valid JSON on a SEPARATE line
4. Do NOT write: Action: tool_name({{}}) - this is WRONG
5. Do NOT generate Observation yourself - wait for it
6. web_search is LIMITED TO 1 USE - make your query count! Be specific and comprehensive in your search query.

EXAMPLE:
Thought: I need to calculate 2 + 2 using the calculator.
Action: calculator
Action Input: {{"expression": "2 + 2"}}
Observation: 4
Thought: I now have the answer.
Final Answer: The result of 2 + 2 is 4.

---
Recent history:
{recent_memory}

Now solve the goal. 

CRITICAL: You MUST put "Action:" on its own line after "Thought:".
CRITICAL: You MUST put "Action Input:" on its own line after "Action:".

Question: {goal}
Thought:"#,
        goal = goal,
        tool_descriptions = tool_descriptions,
        tool_names = tool_names.join(", "),
        recent_memory = recent_memory
    )
}
