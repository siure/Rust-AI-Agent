// src/agent/agent.rs
use super::ActionParser;
use super::build_react_prompt;
use super::memory::{MemoryConfig, MemoryManager, MemoryPriority};
use crate::clients::ChatProvider;
use crate::clients::Message;
use crate::clients::ProviderPreferences;
use crate::tools::Tool;
use anyhow::Result;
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
        println!("\n📋 Full Memory Trace:");
        for entry in self.memory.entries() {
            let priority_icon = match entry.priority {
                MemoryPriority::Critical => "🔴",
                MemoryPriority::High => "🟠",
                MemoryPriority::Normal => "🟢",
                MemoryPriority::Low => "⚪",
            };
            println!(
                "[{}] {} {}: {}",
                entry.timestamp, priority_icon, entry.role, entry.content
            );
        }

        // Count entries by priority
        let mut priority_counts = std::collections::HashMap::new();
        for entry in self.memory.entries() {
            *priority_counts.entry(entry.priority).or_insert(0) += 1;
        }

        println!(
            "\n📊 Memory stats: {} entries, ~{} tokens",
            self.memory.entries().len(),
            self.memory.total_tokens()
        );
        println!(
            "Priority breakdown: Critical={}, High={}, Normal={}, Low={}",
            priority_counts.get(&MemoryPriority::Critical).unwrap_or(&0),
            priority_counts.get(&MemoryPriority::High).unwrap_or(&0),
            priority_counts.get(&MemoryPriority::Normal).unwrap_or(&0),
            priority_counts.get(&MemoryPriority::Low).unwrap_or(&0),
        );
    }

    pub fn add_tool(&mut self, tool: Arc<dyn Tool>) {
        self.tools.insert(tool.name().to_string(), tool);
    }

    pub async fn run(
        &mut self,
        goal: String,
        model: &str,
        provider_prefs: Option<&ProviderPreferences>,
    ) -> Result<String> {
        let parser = ActionParser::new();

        println!("🤖 Agent starting: {}\n", goal);

        for iteration in 0..self.config.max_iterations {
            println!("\n--- Iteration {} ---", iteration + 1);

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

            println!("💭 Thinking...\n");

            let response = if self.config.use_streaming && self.client.supports_streaming() {
                self.stream_response(model, messages, provider_prefs)
                    .await?
            } else {
                self.client
                    .chat_completion(model, messages, provider_prefs)
                    .await?
            };

            let thought_text = response;

            // Add with normal priority
            self.memory.add("thought", thought_text.clone());

            // Print first line as summary
            println!("\n📝 {}", thought_text.lines().next().unwrap_or("..."));

            match parser.parse(&thought_text)? {
                Action::ToolCall { name, input } => {
                    println!("🔧 Action: {}({})", name, input);

                    self.memory.add("action", format!("{} ({})", name, input));

                    let observation = match self.tools.get(&name) {
                        Some(tool) => match tool.execute(input).await {
                            Ok(output) => {
                                let formatted = output.format_for_llm();
                                println!("⏱️  Tool completed in {:?}", output.duration);
                                formatted
                            }
                            Err(e) => {
                                let error_msg = format!("Error: {}", e);
                                // Errors are high priority to keep
                                self.memory.add_with_priority(
                                    "observation",
                                    error_msg.clone(),
                                    MemoryPriority::High,
                                );
                                println!(
                                    "👁️  Observation: {}",
                                    error_msg.lines().next().unwrap_or("...")
                                );
                                continue; // Skip the normal observation add below
                            }
                        },
                        None => {
                            let error_msg = format!("Error: Tool '{}' not found", name);
                            // Tool not found is critical
                            self.memory.add_with_priority(
                                "observation",
                                error_msg.clone(),
                                MemoryPriority::High,
                            );
                            println!(
                                "👁️  Observation: {}",
                                error_msg.lines().next().unwrap_or("...")
                            );
                            continue; // Skip the normal observation add below
                        }
                    };

                    println!(
                        "👁️  Observation: {}",
                        observation.lines().next().unwrap_or("...")
                    );

                    // Normal observations are low priority
                    self.memory
                        .add_with_priority("observation", observation, MemoryPriority::Low);
                }
                Action::FinalAnswer { result } => {
                    println!("\n✅ Final Answer: {}", result);
                    // Final answers are critical to keep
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
