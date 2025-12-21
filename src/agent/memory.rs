//! Token-aware memory management for the agent.

use chrono::{DateTime, Utc};

/// Priority level for memory entries
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum MemoryPriority {
    Low = 0,
    #[default]
    Normal = 1,
    High = 2,
    Critical = 3,
}

/// A single entry in the agent's memory
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryEntry {
    pub role: String,
    pub content: String,
    pub timestamp: DateTime<Utc>,
    /// Estimated token count for this entry
    pub tokens: usize,
    /// Priority level for retention
    pub priority: MemoryPriority,
}

impl MemoryEntry {
    pub fn new(role: &str, content: String) -> Self {
        Self::with_priority(role, content, MemoryPriority::default())
    }

    pub fn with_priority(role: &str, content: String, priority: MemoryPriority) -> Self {
        let tokens = estimate_tokens(&content);
        MemoryEntry {
            role: role.to_string(),
            content,
            timestamp: Utc::now(),
            tokens,
            priority,
        }
    }
}

/// Simple token estimation (approximately 4 characters per token for English)
/// This is a heuristic - real tokenizers vary by model
pub fn estimate_tokens(text: &str) -> usize {
    // More accurate estimation that accounts for:
    // - Whitespace and punctuation as separate tokens
    // - Short words as single tokens
    // - Long words as multiple tokens
    let chars = text.chars().count();
    let words = text.split_whitespace().count();

    // Blend character-based and word-based estimates
    // Average ~1.3 tokens per word, ~4 chars per token
    let char_estimate = chars.div_ceil(4);
    let word_estimate = (words * 13).div_ceil(10); // 1.3 tokens per word

    // Take the average, minimum 1 token if non-empty
    if chars == 0 {
        0
    } else {
        ((char_estimate + word_estimate) / 2).max(1)
    }
}

/// Configuration for memory management
#[derive(Debug, Clone)]
pub struct MemoryConfig {
    /// Maximum tokens to use for memory in prompts
    pub max_memory_tokens: usize,
    /// Whether to summarize old entries when budget is exceeded
    pub enable_summarization: bool,
    /// Token budget reserved for summarized history
    pub summary_budget_tokens: usize,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            max_memory_tokens: 3000,
            enable_summarization: true,
            summary_budget_tokens: 500,
        }
    }
}

/// Manages agent memory with token awareness
pub struct MemoryManager {
    entries: Vec<MemoryEntry>,
    config: MemoryConfig,
    /// Summarized older history
    summary: Option<String>,
    summary_tokens: usize,
}

impl MemoryManager {
    pub fn new(config: MemoryConfig) -> Self {
        Self {
            entries: Vec::new(),
            config,
            summary: None,
            summary_tokens: 0,
        }
    }

    /// Add a new entry to memory
    pub fn push(&mut self, entry: MemoryEntry) {
        self.entries.push(entry);
        self.maybe_summarize();
    }

    /// Add entry by role and content with default priority
    pub fn add(&mut self, role: &str, content: String) {
        self.push(MemoryEntry::new(role, content));
    }

    /// Add entry with specific priority
    pub fn add_with_priority(&mut self, role: &str, content: String, priority: MemoryPriority) {
        self.push(MemoryEntry::with_priority(role, content, priority));
    }

    /// Get total token count of all entries
    pub fn total_tokens(&self) -> usize {
        self.entries.iter().map(|e| e.tokens).sum::<usize>() + self.summary_tokens
    }

    /// Get all entries (for debugging/display)
    pub fn entries(&self) -> &[MemoryEntry] {
        &self.entries
    }

    /// Clear all memory entries and summary
    pub fn clear(&mut self) {
        self.entries.clear();
        self.summary = None;
        self.summary_tokens = 0;
    }

    /// Get memory content that fits within the token budget
    /// Returns (summary_if_any, recent_entries)
    pub fn get_context(&self, available_tokens: usize) -> (Option<&str>, Vec<&MemoryEntry>) {
        let mut budget = available_tokens;
        let mut result = Vec::new();

        // Reserve space for summary if we have one
        let summary_ref = if let Some(ref summary) = self.summary {
            if budget > self.summary_tokens {
                budget -= self.summary_tokens;
                Some(summary.as_str())
            } else {
                None
            }
        } else {
            None
        };

        // First, always include high and critical priority entries
        let high_priority: Vec<&MemoryEntry> = self
            .entries
            .iter()
            .filter(|e| e.priority >= MemoryPriority::High)
            .collect();

        for entry in &high_priority {
            if entry.tokens <= budget {
                budget -= entry.tokens;
                result.push(*entry);
            }
        }

        // Then fill remaining budget with recent entries
        for entry in self.entries.iter().rev() {
            if result.contains(&entry) {
                continue; // Already included
            }
            if entry.tokens <= budget {
                budget -= entry.tokens;
                result.push(entry);
            }
        }

        // Sort by timestamp to maintain chronological order
        result.sort_by_key(|e| e.timestamp);

        (summary_ref, result)
    }

    /// Build a formatted memory string within token budget
    pub fn format_for_prompt(&self, available_tokens: usize) -> String {
        let (summary, entries) = self.get_context(available_tokens);

        let mut parts = Vec::new();

        if let Some(summary_text) = summary {
            parts.push(format!("[Earlier context summary: {}]", summary_text));
        }

        for entry in entries {
            parts.push(format!("{}: {}", entry.role, entry.content));
        }

        if parts.is_empty() {
            "(No previous actions)".to_string()
        } else {
            parts.join("\n")
        }
    }

    /// Check if summarization is needed and perform it
    fn maybe_summarize(&mut self) {
        if !self.config.enable_summarization {
            return;
        }

        let total = self.total_tokens();
        if total <= self.config.max_memory_tokens {
            return;
        }

        // We need to compress - summarize older entries
        let target_reduction =
            total - self.config.max_memory_tokens + self.config.summary_budget_tokens;

        let mut tokens_freed = 0;
        let mut entries_to_remove = 0;

        // Find how many entries to summarize
        for entry in &self.entries {
            if tokens_freed >= target_reduction {
                break;
            }
            tokens_freed += entry.tokens;
            entries_to_remove += 1;
        }

        if entries_to_remove > 0 {
            // Group and summarize entries semantically
            let entries_to_summarize = &self.entries[0..entries_to_remove];
            let summary_text = self.summarize_entries(entries_to_summarize);

            // Append to existing summary
            let new_summary = if let Some(ref existing) = self.summary {
                format!("{}\\n{}", existing, summary_text)
            } else {
                summary_text
            };

            // Truncate summary if too long
            let truncated_summary =
                self.truncate_to_tokens(&new_summary, self.config.summary_budget_tokens);
            self.summary_tokens = estimate_tokens(&truncated_summary);
            self.summary = Some(truncated_summary);

            // Remove summarized entries
            self.entries.drain(0..entries_to_remove);
        }
    }

    /// Group and summarize related entries semantically
    fn summarize_entries(&self, entries: &[MemoryEntry]) -> String {
        let mut summaries = Vec::new();
        let mut i = 0;

        while i < entries.len() {
            let entry = &entries[i];

            // Check if this is a thought-action-observation group
            if entry.role == "thought"
                && i + 2 < entries.len()
                && entries[i + 1].role == "action"
                && entries[i + 2].role == "observation"
            {
                // Summarize the group
                let action_content = &entries[i + 1].content;
                let obs_preview = self.truncate_for_summary(&entries[i + 2].content);
                summaries.push(format!("[{}→{}]", action_content, obs_preview));
                i += 3;
                continue;
            }

            // Otherwise, summarize individual entry
            summaries.push(format!(
                "[{}:{}]",
                entry.role,
                self.truncate_for_summary(&entry.content)
            ));
            i += 1;
        }

        summaries.join(" ")
    }

    /// Truncate content for inclusion in summary
    fn truncate_for_summary(&self, content: &str) -> String {
        const MAX_CHARS: usize = 100;
        if content.len() <= MAX_CHARS {
            content.to_string()
        } else {
            format!("{}...", &content[..MAX_CHARS])
        }
    }

    /// Truncate text to approximately fit token budget
    fn truncate_to_tokens(&self, text: &str, max_tokens: usize) -> String {
        let current_tokens = estimate_tokens(text);
        if current_tokens <= max_tokens {
            return text.to_string();
        }

        // Approximate character limit (4 chars per token)
        let target_chars = max_tokens * 4;
        if text.len() <= target_chars {
            return text.to_string();
        }

        let mut truncated: String = text.chars().take(target_chars - 3).collect();
        truncated.push_str("...");
        truncated
    }
}
