# Vonk CLI

**An open, Rust-powered agentic coding environment for your terminal.**

Vonk CLI is the standalone developer product in the Vonk ecosystem. It is designed to work in any repository and does not require the Vonk AI framework to be installed.

## Product direction

Vonk CLI is inspired by modern agentic coding tools: it should understand a workspace, plan changes, inspect and edit files, execute developer commands with permission checks, and verify its work.

## Status

Early foundation / active development. The initial Rust workspace and command-line foundation are being established. Do not treat planned capabilities as implemented until they are documented and tested.

## Requirements

- Rust stable toolchain
- Windows, macOS, or Linux

## Build

```bash
cargo build
cargo run -- --help
```

## Run

```bash
cargo run -- --version
cargo run -- doctor
cargo run
```

## Configuration

Vonk reads configuration from environment variables for the initial development version:

- `VONK_API_KEY`: API key for an OpenAI-compatible provider
- `VONK_BASE_URL`: API base URL (defaults to `https://api.openai.com/v1`)
- `VONK_MODEL`: model identifier

Never commit API keys. A persistent, cross-platform credential store and project-level configuration are planned.

## Design principles

1. Standalone: no runtime dependency on the Vonk AI Python framework.
2. Rust-first: native executable and async I/O.
3. Provider-flexible: OpenAI-compatible APIs first, additional adapters later.
4. Safe by default: file writes and shell execution must be explicit and permission-gated.
5. Workspace-aware: operate only within the selected project unless the user approves otherwise.

## Roadmap

- [x] Rust CLI foundation
- [ ] Interactive agent session
- [ ] Workspace context and ignore rules
- [ ] Read/write file tools with approval
- [ ] Shell tool with approval
- [ ] Agent tool-calling loop
- [ ] Streaming responses
- [ ] MCP support
- [ ] Custom agents, steering, and hooks
- [ ] Cross-platform release binaries

## License

MIT
