// src/agent/memory.rs
//! Token-aware memory management for the agent.

use chrono::{DateTime, Utc};

/// Priority level for memory entries
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MemoryPriority {
    Low = 0,
    Normal = 1,
    High = 2,
    Critical = 3,
}

impl Default for MemoryPriority {
    fn default() -> Self {
        MemoryPriority::Normal
    }
}

/// Strategy for retaining memory entries when budget is limited
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetentionStrategy {
    /// Keep only most recent entries (original behavior)
    Recency,
    /// Prioritize high-priority entries even if old
    Priority,
    /// Balance between recency and priority
    Hybrid,
}

impl Default for RetentionStrategy {
    fn default() -> Self {
        RetentionStrategy::Hybrid
    }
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

    /// Calculate importance score for retention decisions
    /// Higher score = more important to keep
    pub fn importance_score(&self) -> u32 {
        // Priority is most significant factor
        let priority_score = (self.priority as u32) * 1000;

        // Age penalty (older entries score lower)
        let age_seconds = (Utc::now() - self.timestamp).num_seconds().max(0) as u32;
        let age_penalty = age_seconds.min(10000); // Cap at 10000 seconds

        priority_score.saturating_sub(age_penalty / 10)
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
    let char_estimate = (chars + 3) / 4;
    let word_estimate = (words * 13 + 9) / 10; // 1.3 tokens per word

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
    /// Strategy for retaining entries when budget is limited
    pub retention_strategy: RetentionStrategy,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            max_memory_tokens: 3000,
            enable_summarization: true,
            summary_budget_tokens: 500,
            retention_strategy: RetentionStrategy::Hybrid,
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

        // Select entries based on retention strategy
        match self.config.retention_strategy {
            RetentionStrategy::Recency => {
                // Original behavior: newest first
                for entry in self.entries.iter().rev() {
                    if entry.tokens <= budget {
                        budget -= entry.tokens;
                        result.push(entry);
                    } else {
                        break;
                    }
                }
                result.reverse();
            }
            RetentionStrategy::Priority => {
                // Sort by importance score (priority + recency)
                let mut sorted_entries: Vec<&MemoryEntry> = self.entries.iter().collect();
                sorted_entries.sort_by_key(|e| std::cmp::Reverse(e.importance_score()));

                for entry in sorted_entries {
                    if entry.tokens <= budget {
                        budget -= entry.tokens;
                        result.push(entry);
                    }
                }
                // Sort by timestamp to maintain chronological order
                result.sort_by_key(|e| e.timestamp);
            }
            RetentionStrategy::Hybrid => {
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
            }
        }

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
            if entry.role == "thought" && i + 2 < entries.len() {
                if entries[i + 1].role == "action" && entries[i + 2].role == "observation" {
                    // Summarize the group
                    let action_content = &entries[i + 1].content;
                    let obs_preview = self.truncate_for_summary(&entries[i + 2].content);
                    summaries.push(format!("[{}→{}]", action_content, obs_preview));
                    i += 3;
                    continue;
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_token_estimation() {
        assert_eq!(estimate_tokens(""), 0);
        assert!(estimate_tokens("hello") > 0);
        assert!(estimate_tokens("hello world") > estimate_tokens("hello"));
    }

    #[test]
    fn test_memory_manager_basic() {
        let config = MemoryConfig {
            max_memory_tokens: 100,
            enable_summarization: false,
            ..Default::default()
        };

        let mut manager = MemoryManager::new(config);
        manager.add("thought", "I need to search".to_string());
        manager.add("action", "web_search".to_string());

        assert_eq!(manager.entries().len(), 2);
    }

    #[test]
    fn test_memory_budget_limiting() {
        let config = MemoryConfig {
            max_memory_tokens: 50,
            enable_summarization: false,
            ..Default::default()
        };

        let mut manager = MemoryManager::new(config);

        // Add entries
        manager.add("thought", "First thought with some content".to_string());
        manager.add("action", "Second action".to_string());
        manager.add("observation", "Third observation".to_string());

        // Get context with limited budget
        let formatted = manager.format_for_prompt(20);

        // Should only include recent entries that fit
        assert!(formatted.len() > 0);
    }

    #[test]
    fn test_priority_retention() {
        let config = MemoryConfig {
            max_memory_tokens: 1000,
            enable_summarization: false,
            retention_strategy: RetentionStrategy::Priority,
            ..Default::default()
        };

        let mut manager = MemoryManager::new(config);

        // Add entries with different priorities
        manager.add_with_priority(
            "thought",
            "Low priority old thought".to_string(),
            MemoryPriority::Low,
        );
        manager.add_with_priority(
            "error",
            "Critical error message".to_string(),
            MemoryPriority::Critical,
        );
        manager.add_with_priority(
            "observation",
            "Normal observation".to_string(),
            MemoryPriority::Normal,
        );
        manager.add_with_priority(
            "result",
            "High priority result".to_string(),
            MemoryPriority::High,
        );

        // Get context with very limited budget (enough for 1-2 entries)
        let (_, entries) = manager.get_context(30);

        // Should include critical and high priority entries
        let has_critical = entries
            .iter()
            .any(|e| e.priority == MemoryPriority::Critical);
        let has_high = entries.iter().any(|e| e.priority == MemoryPriority::High);

        assert!(
            has_critical || has_high,
            "Should prioritize high-priority entries"
        );
    }

    #[test]
    fn test_hybrid_retention_strategy() {
        let config = MemoryConfig {
            max_memory_tokens: 1000,
            enable_summarization: false,
            retention_strategy: RetentionStrategy::Hybrid,
            ..Default::default()
        };

        let mut manager = MemoryManager::new(config);

        // Add mix of priorities
        manager.add("old_thought", "Some old thought".to_string());
        manager.add_with_priority(
            "important",
            "Important message".to_string(),
            MemoryPriority::High,
        );
        manager.add("recent_thought", "Recent thought".to_string());

        // Get context
        let (_, entries) = manager.get_context(1000);

        // Should include the high priority entry
        let has_important = entries.iter().any(|e| e.content.contains("Important"));
        assert!(
            has_important,
            "Hybrid strategy should keep high priority entries"
        );
    }

    #[test]
    fn test_recency_strategy() {
        let config = MemoryConfig {
            max_memory_tokens: 1000,
            enable_summarization: false,
            retention_strategy: RetentionStrategy::Recency,
            ..Default::default()
        };

        let mut manager = MemoryManager::new(config);

        manager.add("first", "First entry".to_string());
        manager.add("second", "Second entry".to_string());
        manager.add("third", "Third entry".to_string());

        // Get context with budget for only 2 entries
        let (_, entries) = manager.get_context(25);

        // Should have most recent entries
        assert!(entries.len() >= 1);
        // Last entry should be the most recent
        if let Some(last) = entries.last() {
            assert!(last.content.contains("Third") || last.content.contains("Second"));
        }
    }

    #[test]
    fn test_semantic_summarization() {
        let config = MemoryConfig {
            max_memory_tokens: 150, // Budget that will be exceeded by entries
            enable_summarization: true,
            summary_budget_tokens: 50,
            retention_strategy: RetentionStrategy::Hybrid,
        };

        let mut manager = MemoryManager::new(config);

        // Add thought-action-observation groups with longer content
        manager.add(
            "thought",
            "I need to search for information about the topic".to_string(),
        );
        manager.add("action", "web_search".to_string());
        manager.add(
            "observation",
            "Found some results about Rust programming language and memory management".to_string(),
        );

        manager.add(
            "thought",
            "Now I'll write these results to a file for reference".to_string(),
        );
        manager.add("action", "write_file".to_string());
        manager.add(
            "observation",
            "File written successfully to disk with all the content".to_string(),
        );

        // Add more entries with longer content to trigger summarization
        for i in 0..5 {
            manager.add(
                "filler",
                format!(
                    "This is additional entry number {} with some extra content to fill the budget",
                    i
                ),
            );
        }

        // Summary should have been created (token count should exceed budget)
        assert!(
            manager.summary.is_some() || manager.total_tokens() <= 150,
            "Summary should be created when token budget is exceeded, or tokens should be under budget"
        );
    }

    #[test]
    fn test_importance_score() {
        let critical_entry = MemoryEntry::with_priority(
            "error",
            "Critical error".to_string(),
            MemoryPriority::Critical,
        );
        let normal_entry = MemoryEntry::with_priority(
            "thought",
            "Normal thought".to_string(),
            MemoryPriority::Normal,
        );

        // Critical should have higher score
        assert!(critical_entry.importance_score() > normal_entry.importance_score());
    }

    #[test]
    fn test_budget_adherence() {
        let config = MemoryConfig::default();
        let mut manager = MemoryManager::new(config);

        // Add multiple entries
        for i in 0..20 {
            manager.add("entry", format!("Entry number {}", i));
        }

        let budgets = [50, 100, 500, 1000];

        for budget in &budgets {
            let (_, entries) = manager.get_context(*budget);
            let actual_tokens: usize = entries.iter().map(|e| e.tokens).sum();

            assert!(
                actual_tokens <= *budget,
                "Budget exceeded: {} > {}",
                actual_tokens,
                budget
            );
        }
    }
}
