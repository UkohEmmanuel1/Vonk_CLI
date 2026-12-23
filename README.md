# Vonk

Vonk is a local-first Rust coding-agent foundation for the terminal. This branch implements the first two foundation phases: Rust application structure and read-only workspace intelligence.

## Current scope

- Modular CLI, configuration, provider and session layers.
- OpenAI-compatible Chat Completions adapter.
- Persistent local sessions with list and resume commands.
- Project-root discovery using Git metadata and common language manifests.
- Git-aware file indexing, text search and bounded project context.
- Project manifests and guidance files are prioritised in model context.
- No shell execution, file editing, MCP tools or autonomous tool loop yet.

## Requirements

- Rust stable toolchain.
- An API key for an OpenAI-compatible provider.

## Configure (Windows CMD)

    set VONK_API_KEY=your_api_key
    set VONK_BASE_URL=https://api.openai.com/v1
    set VONK_MODEL=gpt-4o-mini
    set VONK_TIMEOUT_SECS=90

The default provider endpoint and model are OpenAI's /v1 API and gpt-4o-mini. Set VONK_BASE_URL and VONK_MODEL for a compatible endpoint/model. Provider keys are read from the environment and are not written to session files.

## Commands

    cargo run -- doctor
    cargo run -- workspace .
    cargo run -- search "TODO" --path .
    cargo run -- context .
    cargo run -- run "Explain this project"
    cargo run -- chat
    cargo run -- sessions
    cargo run -- resume SESSION_ID
    cargo fmt --all -- --check
    cargo clippy --all-targets --all-features -- -D warnings
    cargo test --all-targets

## Workspace behaviour

Vonk respects Git ignore and exclude rules, skips common generated and private directories, ignores hidden files by default, and filters common credential/key filenames and extensions. Search skips files larger than 1 MB. Context output is bounded to 12,000 bytes for model requests and treats repository content as untrusted reference data.

**Review context before sending it to a remote model.** Workspace indexing is read-only. The current implementation does not execute commands or modify project files.

## Local session storage

Sessions are stored as JSON under the operating system's local application-data directory at vonk/sessions. Do not put secrets in prompts: session transcripts are persisted locally in plaintext.

## CI

GitHub Actions is configured to run formatting, Clippy and tests on pushes to feature branches and pull requests to main. A successful CI run is required before this branch is ready to merge.