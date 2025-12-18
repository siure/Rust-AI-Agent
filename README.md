# Rust AI Agent

An autonomous, extensible AI agent built in Rust that can use various tools to accomplish complex goals. 

The agent uses a "Reasoning and Acting" (ReAct) pattern, allowing it to think through a problem, decide on an action, execute it using a tool, and observe the result before continuing.

## 🚀 Features

- **Autonomous Goal Pursuit**: Set a complex goal, and the agent iterates until it finds a solution or reaches the maximum iteration limit.
- **Multi-Provider Support**: Compatible with OpenAI, Anthropic, and other providers via openrouter.
- **Smart Memory Management**: Implements semantic summarization and priority-based memory management to keep the context window efficient.
- **Tool Use capabilities**:
  - 🧮 **Calculator**: Evaluate complex mathematical expressions.
  - 📂 **File Operations**: Read, write, list, and manage files in a sandboxed `agent_workspace`.
  - 📅 **DateTime**: Get current date and time information.
  - 🔍 **Web Search**: Search the web for real-time information using Serper.dev.
- **Interactive Chat Mode**: A conversational interface for interacting with the agent.
- **Streaming Output**: Real-time feedback as the agent "thinks" and performs actions.

## 🛠️ Installation

### Prerequisites

- [Rust and Cargo](https://rustup.rs/) (2024 edition recommended)
- API keys for your preferred AI provider (OpenAI, Anthropic, etc.)
- Serper.dev API key for web search capabilities.

### Setup

1. Clone the repository:
   ```bash
   git clone <repository-url>
   cd rust-agent
   ```

2. Create a `.env` file in the project root:
   ```bash
   OPENAI_API_KEY=your_openai_key
   # OR
   ANTHROPIC_API_KEY=your_anthropic_key
   # Optional:
   SERPER_API_KEY=your_serper_key
   ```

3. Build the project:
   ```bash
   cargo build --release
   ```

## 📖 Usage

### Interactive Chat Mode (Default)
Start a conversation with the agent:
```bash
cargo run
```
Available commands in chat:
- `/quit` or `/exit`: End the session.
- `/clear`: Clear conversation memory.
- `/memory`: Show current memory trace.
- `/help`: Show help message.

### Single Goal Mode
Run the agent to accomplish a specific task and exit:
```bash
cargo run -- --goal "Write a short poem about Rust and save it to rust_poem.txt"
```

### CLI Options
```bash
cargo run -- --help
```
- `-m, --model <MODEL>`: Specify the model (default: `openai/gpt-4o-mini`).
- `-i, --max-iterations <NUM>`: Set maximum iterations (default: 5).
- `-v, --verbose`: Show detailed debug information and memory traces.
- `--no-stream`: Disable streaming output.

## 📂 Project Structure

- `src/agent/`: Core agent logic, memory management, and ReAct loop.
- `src/clients/`: API clients for different AI providers.
- `src/tools/`: Implementations of various tools available to the agent.
- `src/main.rs`: CLI entry point and orchestration.

## 🔧 Extending the Agent

Adding new tools is simple:
1. Implement the `Tool` trait in `src/tools/`.
2. Register the tool in `src/main.rs` within the `setup_tools` function.

## ⚠️ Safety Warning

This agent can execute file system operations and perform web searches. It is designed to operate within the `agent_workspace` directory for file operations, but always review its actions in a safe environment.
