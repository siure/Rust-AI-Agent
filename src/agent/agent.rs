//! Core agent implementation using the ReAct (Reasoning and Acting) pattern.
//!
//! The agent operates in a loop:
//! 1. Build a prompt with the goal, available tools, and memory context
//! 2. Send to LLM and receive a "thought" with an action or final answer
//! 3. If action: execute the tool and record the observation
//! 4. If final answer: return the result
//! 5. Repeat until max iterations or final answer

use super::ActionParser;
use super::build_react_prompt;
use super::memory::{MemoryConfig, MemoryManager, MemoryPriority};
use crate::clients::ChatProvider;
use crate::clients::Message;
use crate::clients::ProviderPreferences;
use crate::tools::Tool;
use anyhow::Result;
use colored::Colorize;
use futures::StreamExt;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{self, Write};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub enum Action {
    ToolCall { name: String, input: Value },
    FinalAnswer { result: String },
}

/// Configuration for the agent
#[derive(Debug, Clone)]
pub struct AgentConfig {
    /// Maximum iterations before giving up
    pub max_iterations: usize,
    /// Whether to use streaming for LLM responses
    pub use_streaming: bool,
    /// Memory configuration
    pub memory_config: MemoryConfig,
    /// Token budget for memory in prompts
    pub memory_token_budget: usize,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_iterations: 5,
            use_streaming: true,
            memory_config: MemoryConfig::default(),
            memory_token_budget: 2000,
        }
    }
}

pub struct Agent {
    client: Arc<dyn ChatProvider>,
    tools: HashMap<String, Arc<dyn Tool>>,
    memory: MemoryManager,
    config: AgentConfig,
}

impl Agent {
    #[allow(dead_code)]
    pub fn new(client: Arc<dyn ChatProvider>, max_iter: usize) -> Self {
        let config = AgentConfig {
            max_iterations: max_iter,
            ..Default::default()
        };
        Self::with_config(client, config)
    }

    pub fn with_config(client: Arc<dyn ChatProvider>, config: AgentConfig) -> Self {
        Agent {
            client,
            tools: HashMap::new(),
            memory: MemoryManager::new(config.memory_config.clone()),
            config,
        }
    }

    pub fn print_memory_trace(&self) {
        println!("\n{}", "[Memory Trace]".cyan().bold());
        for entry in self.memory.entries() {
            let priority_icon = match entry.priority {
                MemoryPriority::Critical => "[!]".red().bold(),
                MemoryPriority::High => "[H]".yellow(),
                MemoryPriority::Normal => "[N]".white(),
                MemoryPriority::Low => "[L]".dimmed(),
            };
            println!(
                "{} {} {}: {}",
                format!("[{}]", entry.timestamp).dimmed(),
                priority_icon,
                entry.role.cyan(),
                entry.content
            );
        }

        let mut priority_counts = std::collections::HashMap::new();
        for entry in self.memory.entries() {
            *priority_counts.entry(entry.priority).or_insert(0) += 1;
        }

        println!(
            "\n{} Memory: {} entries, ~{} tokens",
            "[Stats]".blue().bold(),
            self.memory.entries().len().to_string().yellow(),
            self.memory.total_tokens().to_string().yellow()
        );
        println!(
            "Priority: {}={}, {}={}, {}={}, {}={}",
            "Critical".red(),
            priority_counts.get(&MemoryPriority::Critical).unwrap_or(&0),
            "High".yellow(),
            priority_counts.get(&MemoryPriority::High).unwrap_or(&0),
            "Normal".white(),
            priority_counts.get(&MemoryPriority::Normal).unwrap_or(&0),
            "Low".dimmed(),
            priority_counts.get(&MemoryPriority::Low).unwrap_or(&0),
        );
    }

    pub fn add_tool(&mut self, tool: Arc<dyn Tool>) {
        self.tools.insert(tool.name().to_string(), tool);
    }

    /// Clear the agent's memory
    pub fn clear_memory(&mut self) {
        self.memory.clear();
    }

    /// Reset tool state for a new goal (e.g., web search usage counter)
    pub fn reset_tools(&self) {
        for tool in self.tools.values() {
            tool.reset();
        }
    }

    pub async fn run(
        &mut self,
        goal: String,
        model: &str,
        provider_prefs: Option<&ProviderPreferences>,
    ) -> Result<String> {
        // Reset tool state for new goal (e.g., web search limit)
        self.reset_tools();

        let parser = ActionParser::new();

        println!("{} Starting: {}\n", "[Agent]".cyan().bold(), goal.white());

        for iteration in 0..self.config.max_iterations {
            println!(
                "\n{}",
                format!(
                    "━━━ Iteration {}/{} ━━━",
                    iteration + 1,
                    self.config.max_iterations
                )
                .dimmed()
            );

            let prompt = build_react_prompt(
                &goal,
                &self.tools.values().cloned().collect::<Vec<_>>(),
                &self.memory,
                self.config.memory_token_budget,
            );

            let messages = vec![Message {
                role: "user".to_string(),
                content: prompt,
            }];

            println!("{}", "[Thinking...]".yellow().italic());

            let response = if self.config.use_streaming && self.client.supports_streaming() {
                self.stream_response(model, messages, provider_prefs)
                    .await?
            } else {
                self.client
                    .chat_completion(model, messages, provider_prefs)
                    .await?
            };

            let thought_text = response;

            self.memory.add("thought", thought_text.clone());

            println!(
                "\n{} {}",
                "[Thought]".blue().bold(),
                thought_text.lines().next().unwrap_or("...").white()
            );

            match parser.parse(&thought_text)? {
                Action::ToolCall { name, input } => {
                    println!(
                        "{} {}({})",
                        "[Action]".magenta().bold(),
                        name.yellow(),
                        input.to_string().dimmed()
                    );

                    self.memory.add("action", format!("{} ({})", name, input));

                    let observation = match self.tools.get(&name) {
                        Some(tool) => match tool.execute(input).await {
                            Ok(output) => {
                                let formatted = output.format_for_llm();
                                println!(
                                    "{} Tool completed in {:?}",
                                    "[Result]".green(),
                                    output.duration
                                );
                                formatted
                            }
                            Err(e) => {
                                let error_msg = format!("Error: {}", e);
                                self.memory.add_with_priority(
                                    "observation",
                                    error_msg.clone(),
                                    MemoryPriority::High,
                                );
                                eprintln!(
                                    "{} {}",
                                    "[Error]".red().bold(),
                                    error_msg.lines().next().unwrap_or("...").red()
                                );
                                continue;
                            }
                        },
                        None => {
                            let error_msg = format!("Tool '{}' not found", name);
                            self.memory.add_with_priority(
                                "observation",
                                error_msg.clone(),
                                MemoryPriority::High,
                            );
                            eprintln!("{} {}", "[Error]".red().bold(), error_msg.red());
                            continue;
                        }
                    };

                    println!(
                        "{} {}",
                        "[Observation]".cyan(),
                        observation.lines().next().unwrap_or("...").dimmed()
                    );

                    self.memory
                        .add_with_priority("observation", observation, MemoryPriority::Low);
                }
                Action::FinalAnswer { result } => {
                    println!("\n{} {}", "[Complete]".green().bold(), result.white());
                    self.memory.add_with_priority(
                        "final_answer",
                        result.clone(),
                        MemoryPriority::Critical,
                    );
                    return Ok(result);
                }
            }

            tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        }

        Err(anyhow::anyhow!(
            "Max iterations ({}) reached without final answer",
            self.config.max_iterations
        ))
    }

    async fn stream_response(
        &self,
        model: &str,
        messages: Vec<Message>,
        provider_prefs: Option<&ProviderPreferences>,
    ) -> Result<String, crate::error::ApiError> {
        let mut stream = self
            .client
            .chat_completion_stream(model, messages, provider_prefs)
            .await?;

        let mut full_response = String::new();

        while let Some(result) = stream.next().await {
            match result {
                Ok(chunk) => {
                    print!("{}", chunk);
                    io::stdout().flush().ok();
                    full_response.push_str(&chunk);
                }
                Err(e) => return Err(e),
            }
        }

        println!(); // Newline after streaming
        Ok(full_response)
    }
}
