//! # Rust AI Agent
//!
//! CLI entry point for the autonomous AI agent.
//!
//! This module handles command-line argument parsing and orchestrates
//! the agent's execution in either single-goal or interactive chat mode.

mod agent;
mod clients;
mod error;
mod http;
mod retry;
mod tools;

use anyhow::Result;
use clap::{Parser, Subcommand};
use clients::{ChatProvider, ProviderConfig, ProviderPreferences};
use colored::Colorize;
use dotenv::dotenv;
use std::io::{self, Write};
use std::sync::Arc;

pub use tools::Tool;

use crate::agent::agent::{Agent, AgentConfig};
use crate::agent::memory::MemoryConfig;

/// AI Agent CLI - An autonomous AI agent with tool use capabilities
#[derive(Parser, Debug)]
#[command(name = "rust-agent")]
#[command(version = "0.1.0")]
#[command(about = "An autonomous AI agent that can use tools to accomplish tasks")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Run a single goal directly (shorthand for `run --goal`)
    #[arg(short, long)]
    goal: Option<String>,

    /// Model to use
    #[arg(short, long, default_value = "openai/gpt-oss-120b:free")]
    model: String,

    /// Maximum iterations for the agent
    #[arg(long, default_value = "10")]
    max_iterations: usize,

    /// Disable streaming output
    #[arg(long)]
    no_stream: bool,

    /// Show debug information
    #[arg(short, long)]
    verbose: bool,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run a single goal and exit
    Run {
        /// The goal for the agent to accomplish
        #[arg(short, long)]
        goal: String,
    },
    /// Start interactive chat mode
    Chat,
    /// List available tools
    Tools,
}

fn create_agent(
    client: Arc<dyn ChatProvider>,
    max_iterations: usize,
    use_streaming: bool,
) -> Agent {
    let config = AgentConfig {
        max_iterations,
        use_streaming,
        memory_config: MemoryConfig::default(),
        memory_token_budget: 2000,
    };
    Agent::with_config(client, config)
}

fn setup_tools(agent: &mut Agent) -> Result<()> {
    agent.add_tool(Arc::new(tools::CalculatorTool));

    let sandbox = std::env::current_dir()?.join("agent_workspace");
    std::fs::create_dir_all(&sandbox)?;
    agent.add_tool(Arc::new(tools::FileTool::new(sandbox)));

    agent.add_tool(Arc::new(tools::DateTimeTool));

    // Web search is optional - show warning if API key is missing
    match tools::WebSearchTool::try_new() {
        Ok(tool) => agent.add_tool(Arc::new(tool)),
        Err(msg) => {
            eprintln!("{} {}", "[Warning]".yellow().bold(), msg);
        }
    }

    Ok(())
}

async fn run_single_goal(
    agent: &mut Agent,
    goal: String,
    model: &str,
    provider_prefs: Option<&ProviderPreferences>,
    verbose: bool,
) -> Result<()> {
    println!("\n{} {}\n", "[Goal]".cyan().bold(), goal.white());

    match agent.run(goal, model, provider_prefs).await {
        Ok(result) => println!("\n{} {}", "[Success]".green().bold(), result),
        Err(e) => eprintln!("\n{} {}", "[Failed]".red().bold(), e),
    }

    if verbose {
        agent.print_memory_trace();
    }

    Ok(())
}

async fn run_chat_mode(
    agent: &mut Agent,
    model: &str,
    provider_prefs: Option<&ProviderPreferences>,
    verbose: bool,
) -> Result<()> {
    println!("\n{}", "═══ AI Agent Chat Mode ═══".cyan().bold());
    println!(
        "{}",
        "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━".dimmed()
    );
    println!("\nType your goals or questions. Commands:");
    println!("  {}  - Exit chat mode", "/quit, /exit".yellow());
    println!("  {}        - Clear conversation memory", "/clear".yellow());
    println!("  {}       - Show memory trace", "/memory".yellow());
    println!("  {}         - Show this help", "/help".yellow());
    println!(
        "\n{}",
        "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━".dimmed()
    );

    loop {
        print!("\n{} ", "You:".green().bold());
        io::stdout().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let input = input.trim();

        if input.is_empty() {
            continue;
        }

        if input.starts_with('/') {
            match input.to_lowercase().as_str() {
                "/quit" | "/exit" | "/q" => {
                    println!("\n{}\n", "Goodbye!".cyan());
                    break;
                }
                "/clear" => {
                    agent.clear_memory();
                    println!("{} Memory cleared.", "[Cleared]".yellow());
                    continue;
                }
                "/memory" => {
                    agent.print_memory_trace();
                    continue;
                }
                "/help" => {
                    println!("\n{}:", "Commands".cyan().bold());
                    println!("  {}  - Exit chat mode", "/quit, /exit".yellow());
                    println!("  {}        - Clear conversation memory", "/clear".yellow());
                    println!("  {}       - Show memory trace", "/memory".yellow());
                    println!("  {}         - Show this help", "/help".yellow());
                    continue;
                }
                _ => {
                    println!(
                        "{} Unknown command: {}. Type {} for help.",
                        "[?]".yellow(),
                        input.red(),
                        "/help".yellow()
                    );
                    continue;
                }
            }
        }

        println!();
        match agent.run(input.to_string(), model, provider_prefs).await {
            Ok(result) => {
                println!("\n{} {}", "[Agent]".cyan().bold(), result);
            }
            Err(e) => {
                eprintln!("\n{} {}", "[Error]".red().bold(), e);
            }
        }

        if verbose {
            agent.print_memory_trace();
        }
    }

    Ok(())
}

fn list_tools() {
    println!("\n{}", "═══ Available Tools ═══".cyan().bold());
    println!(
        "{}",
        "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━".dimmed()
    );

    println!(
        "  {} - Evaluate mathematical expressions",
        "calculator".yellow()
    );
    println!(
        "  {}   - Read, write, and manage files",
        "file_ops".yellow()
    );
    println!("  {}    - Get current date and time", "datetime".yellow());
    println!(
        "  {}  - Search the web for information",
        "web_search".yellow()
    );

    println!(
        "\n{}",
        "━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━".dimmed()
    );
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();

    let cli = Cli::parse();

    // Initialize HTTP client
    http::init_http_client(http::HttpClientConfig::default());

    // Load provider config
    let config = ProviderConfig::from_env()?;
    let client: Arc<dyn ChatProvider> = config.create_client();

    // Create agent with CLI options
    let mut agent = create_agent(client, cli.max_iterations, !cli.no_stream);
    setup_tools(&mut agent)?;

    // Provider preferences (could be made configurable via CLI)
    let provider_prefs = ProviderPreferences::default();

    // Handle commands
    match cli.command {
        Some(Commands::Run { goal }) => {
            run_single_goal(
                &mut agent,
                goal,
                &cli.model,
                Some(&provider_prefs),
                cli.verbose,
            )
            .await?;
        }
        Some(Commands::Chat) => {
            run_chat_mode(&mut agent, &cli.model, Some(&provider_prefs), cli.verbose).await?;
        }
        Some(Commands::Tools) => {
            list_tools();
        }
        None => {
            // If --goal was provided, run single goal
            if let Some(goal) = cli.goal {
                run_single_goal(
                    &mut agent,
                    goal,
                    &cli.model,
                    Some(&provider_prefs),
                    cli.verbose,
                )
                .await?;
            } else {
                // Default: start chat mode
                println!(
                    "{}: Use {} for single-task mode.\n",
                    "Tip".blue().bold(),
                    "--goal \"your goal\"".yellow()
                );
                run_chat_mode(&mut agent, &cli.model, Some(&provider_prefs), cli.verbose).await?;
            }
        }
    }

    Ok(())
}
