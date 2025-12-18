// src/main.rs
mod agent;
mod clients;
mod error;
mod http;
mod retry;
mod tools;

use anyhow::Result;
use clap::{Parser, Subcommand};
use clients::{ChatProvider, ProviderConfig, ProviderPreferences};
use dotenv::dotenv;
use std::io::{self, Write};
use std::sync::Arc;

pub use tools::Tool;

use crate::agent::agent::{Agent, AgentConfig};
use crate::agent::memory::MemoryConfig;

/// AI Agent CLI - An autonomous AI agent with tool use capabilities
#[derive(Parser, Debug)]
#[command(name = "rust-agent")]
#[command(author = "Your Name")]
#[command(version = "0.1.0")]
#[command(about = "An autonomous AI agent that can use tools to accomplish tasks")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Run a single goal directly (shorthand for `run --goal`)
    #[arg(short, long)]
    goal: Option<String>,

    /// Model to use (e.g., "openai/gpt-4", "anthropic/claude-3")
    #[arg(short, long, default_value = "openai/gpt-4o-mini")]
    model: String,

    /// Maximum iterations for the agent
    #[arg(long, default_value = "5")]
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
    agent.add_tool(Arc::new(tools::WebSearchTool::new()));

    Ok(())
}

async fn run_single_goal(
    agent: &mut Agent,
    goal: String,
    model: &str,
    provider_prefs: Option<&ProviderPreferences>,
    verbose: bool,
) -> Result<()> {
    println!("\n🎯 Goal: {}\n", goal);

    match agent.run(goal, model, provider_prefs).await {
        Ok(result) => println!("\n✅ Success: {}", result),
        Err(e) => eprintln!("\n❌ Failed: {}", e),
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
    println!("\n🤖 AI Agent Chat Mode");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");
    println!("Type your goals or questions. Commands:");
    println!("  /quit, /exit  - Exit chat mode");
    println!("  /clear        - Clear conversation memory");
    println!("  /memory       - Show memory trace");
    println!("  /help         - Show this help");
    println!("\n━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");

    loop {
        // Print prompt
        print!("You: ");
        io::stdout().flush()?;

        // Read user input
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let input = input.trim();

        // Handle empty input
        if input.is_empty() {
            continue;
        }

        // Handle commands
        if input.starts_with('/') {
            match input.to_lowercase().as_str() {
                "/quit" | "/exit" | "/q" => {
                    println!("\n👋 Goodbye!\n");
                    break;
                }
                "/clear" => {
                    // Create a fresh agent with same config
                    println!("🧹 Memory cleared.\n");
                    continue;
                }
                "/memory" => {
                    agent.print_memory_trace();
                    println!();
                    continue;
                }
                "/help" => {
                    println!("\nCommands:");
                    println!("  /quit, /exit  - Exit chat mode");
                    println!("  /clear        - Clear conversation memory");
                    println!("  /memory       - Show memory trace");
                    println!("  /help         - Show this help\n");
                    continue;
                }
                _ => {
                    println!(
                        "❓ Unknown command: {}. Type /help for available commands.\n",
                        input
                    );
                    continue;
                }
            }
        }

        // Run the goal
        println!();
        match agent.run(input.to_string(), model, provider_prefs).await {
            Ok(result) => {
                println!("\n🤖 Agent: {}\n", result);
            }
            Err(e) => {
                eprintln!("\n❌ Error: {}\n", e);
            }
        }

        if verbose {
            agent.print_memory_trace();
        }
    }

    Ok(())
}

fn list_tools() {
    println!("\n📦 Available Tools:");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");

    println!("  calculator    - Evaluate mathematical expressions");
    println!("  file_ops      - Read, write, and manage files in workspace");
    println!("  datetime      - Get current date and time");
    println!("  web_search    - Search the web for information");

    println!("\n━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");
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
                    "💡 Tip: Use --goal \"your goal\" for single-task mode, or `chat` for interactive mode.\n"
                );
                run_chat_mode(&mut agent, &cli.model, Some(&provider_prefs), cli.verbose).await?;
            }
        }
    }

    Ok(())
}
