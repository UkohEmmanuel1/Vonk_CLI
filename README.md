# Vonk CLI

**An open, multi-provider AI developer terminal — now being consolidated into a standalone Rust product.**

Repository: https://github.com/UkohEmmanuel1/Vonk_CLI

Vonk CLI is the standalone terminal product in the Vonk ecosystem. It does not require the Vonk AI framework. This repository contains the original working Vonk terminal clients (including their UI, provider/model selection, commands, skills and MCP integrations) alongside the new Rust implementation.

## What's included right now

### Original full-featured terminal clients

The existing Node.js and Python implementations have been imported into this repository without removing their existing functionality:

- [Node.js CLI source](compat/node/) — full-screen green-and-amber terminal workspace, conversation UI, command palette, provider setup, model selection, skills and MCP commands.
- [Python CLI source](compat/python/) — Python terminal client with the same provider/model workflow and interactive workspace.
- [Original terminal guide](docs/original-cli-terminal.md) — key bindings, commands, providers, model presets, setup and security notes.
- [Original release guide](docs/original-cli-releasing.md).

These are the most complete usable CLI implementations in this repository today. They are preserved as compatibility implementations while the Rust CLI is developed to absorb their capabilities.

### Rust CLI

The Rust application lives at the repository root (Cargo.toml and src/). It is the intended long-term primary implementation. Its current feature set is smaller than the imported Node/Python clients; see the roadmap below.

## Run the existing CLI today

### Node.js (20.3+)

From the repository root:

```bash
cd compat/node
npm install -g .
vonk
```

Or run without global installation:

```bash
cd compat/node
node bin/nexus-ai.js
```

### Python (3.10+)

From the repository root:

```bash
python -m pip install ./compat/python
vonk
```

The Python and Node clients use the vonk command name. Avoid installing both globally at the same time unless you intentionally manage PATH precedence.

## Existing terminal experience

- Dark terminal workspace with green and amber accents and Vonk branding.
- Conversation history and persistent prompt composer.
- Command palette using / or Ctrl+P.
- F2 model selector; F3 provider connection; Esc cancels a request.
- Plain chat mode for scripts and simpler terminals.
- Windows CMD, PowerShell and modern ANSI terminal support in the original clients.

## Existing commands

```bash
vonk                         # open interactive workspace
vonk chat                    # start chat
vonk chat --plain            # plain terminal chat
vonk models                  # list supported providers and model presets
vonk models huggingface      # list Hugging Face model aliases
vonk use deepseek deepseek-chat
vonk login deepseek
vonk logout deepseek
vonk status
vonk connect                 # provider connection UI
vonk ui                      # open terminal workspace

vonk skills list
vonk skills add ./SKILL.md --name review
vonk skills disable review

vonk mcp list
vonk mcp add demo node ./server.js
vonk mcp tools demo --yes
vonk mcp call demo tool_name '{"argument":"value"}' --yes
```

Chat supports file attachments and generation controls:

```bash
vonk chat --file src/main.rs "Review this file"
vonk chat --provider huggingface --model qwen --max-tokens 2048 "Review this"
vonk chat --temperature 0.5 --max-tokens 1024 "Explain this design"
```

## Model providers already supported by the imported clients

| Provider | Example model / preset |
|---|---|
| Ollama | qwen2.5-coder:1.5b |
| OpenAI | gpt-4.1-mini |
| DeepSeek | deepseek-chat |
| Groq | llama-3.3-70b-versatile |
| Together AI | meta-llama/Llama-3.3-70B-Instruct-Turbo |
| Fireworks | accounts/fireworks/models/llama-v3p3-70b-instruct |
| OpenRouter | openrouter/free |
| Mistral | mistral-small-latest |
| Hugging Face | Qwen, DeepSeek and MiMo presets |
| OpenCode | big-pickle |
| Google | gemini-2.5-flash |
| xAI | grok-3-mini |
| Anthropic | claude-sonnet-4-5 |

Provider access, model IDs, account eligibility, rate limits and pricing are controlled by each provider and can change. Hosted free-tier models still require the user's account/token and available quota. Ollama requires a local installation and downloaded model weights.

Example setup:

```bash
vonk login deepseek
vonk use deepseek deepseek-chat
vonk chat
```

For Hugging Face:

```bash
vonk login huggingface
vonk use huggingface qwen
vonk models huggingface
```

For OpenCode Big Pickle:

```bash
vonk login opencode
vonk use opencode big-pickle
vonk chat
```

See the complete terminal guide at docs/original-cli-terminal.md for provider credentials, model aliases, access caveats and configuration.

## Skills and MCP

- Skills are local instruction files added to the prompt when enabled. They do not execute code.
- MCP supports stdio servers, listing tools and explicitly invoking tools with user confirmation or --yes.
- MCP programs run with the operating-system user's permissions. They are not sandboxed.
- The imported original clients are read-only for core chat: they do not autonomously edit project files or execute shell commands as an agent.

## Rust development

```bash
cargo build
cargo run -- --help
cargo run -- doctor
```

Initial Rust configuration: VONK_API_KEY, VONK_BASE_URL (defaults to OpenAI-compatible API base), and VONK_MODEL.

The Rust implementation is currently a foundation, not yet a feature-complete port of the imported clients.

## Consolidation roadmap

- [x] Import original Node.js terminal UI and command implementation.
- [x] Import original Python terminal UI and command implementation.
- [x] Preserve provider adapters, model presets, skills and stdio MCP workflows.
- [x] Add Rust project foundation.
- [ ] Port the full terminal UI and command palette to Rust.
- [ ] Port all provider adapters and model presets to Rust.
- [ ] Port secure credential handling and persistent settings.
- [ ] Port skills and MCP workflows.
- [ ] Add workspace indexing and project context.
- [ ] Add agentic file editing and shell execution with explicit permission controls.
- [ ] Add automated parity tests and cross-platform releases.

## Important architecture decision

The Node.js and Python clients are retained under compat/ so the current functionality remains usable while Rust parity is built. The target is one primary Rust Vonk CLI, not three permanently separate products. The original Vonk AI framework remains a separate project and is not a runtime dependency.

## License

MIT. See the imported client license files in compat/node/LICENSE and compat/python/LICENSE.