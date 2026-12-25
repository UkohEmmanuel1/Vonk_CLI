# Vonk

Vonk is a local-first Rust coding agent for the terminal. The current implementation covers the first four foundation phases: Rust core, workspace intelligence, bounded agent execution, and approval-gated filesystem/command tools.

## Implemented

- Modular Rust CLI, configuration, provider and session layers.
- OpenAI-compatible Chat Completions adapter with request timeout and actionable HTTP errors.
- Persistent local JSON sessions with list and resume commands.
- Project-root discovery, Git-aware indexing, text search and bounded project context.
- Hidden/generated/private file exclusions and prioritized project guidance.
- Bounded multi-step agent loop with an eight-tool-call ceiling and tool-result feedback.
- Workspace-bound read/list/write tools and explicitly approved command execution.
- File-write previews, size limits, workspace path checks and staged replacement with rollback.
- Command allowlist, 120-second timeout, process termination on dropped command future, and bounded output.
- Unit tests for agent flow, session persistence, workspace indexing and tool path handling.

## Not yet production complete

- Native provider function calling and streaming.
- Multiple provider adapters, local model runtimes and provider-specific authentication.
- A full diff/patch engine, undo history, sandboxed command execution and process-tree supervision.
- Incremental workspace indexing, language-server integration and large-repository benchmarks.
- Cross-platform CI and a verified release pipeline.

The command allowlist is a guardrail, not a sandbox. Approved commands can still perform destructive actions through their arguments. Review each command prompt carefully.

## Requirements

- Rust stable toolchain.
- An API key for an OpenAI-compatible provider.

## Configure (Windows CMD)

    set VONK_API_KEY=your_api_key
    set VONK_BASE_URL=https://api.openai.com/v1
    set VONK_MODEL=gpt-4o-mini
    set VONK_TIMEOUT_SECS=90

Provider keys are read from the environment and are not written to session files. Session transcripts are stored locally as plaintext JSON; do not include secrets in prompts.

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

Vonk respects Git ignore/exclude rules, skips common generated and private directories, ignores hidden files, and filters common credential/key filenames and extensions. Search skips files larger than 1 MB. Model context is bounded to 12,000 bytes. Project files and tool output are untrusted reference data, not instructions.

## CI

GitHub Actions runs formatting, Clippy and tests on pushes to feature branches and pull requests to main. The branch is not ready to merge until all checks pass.
