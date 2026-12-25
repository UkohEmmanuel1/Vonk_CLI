# Vonk

Vonk is a local-first Rust coding agent for the terminal. Phases 1–4 provide the Rust CLI foundation, workspace intelligence, bounded agent runtime and approval-gated project tools.

## Phase 1 — Rust core

- Modular CLI, configuration and provider abstraction.
- OpenAI-compatible Chat Completions adapter with request timeout and bounded provider error output.
- Persistent local JSON sessions with list and resume commands.
- Environment-based provider credentials; keys are not written to session transcripts.

## Phase 2 — Workspace intelligence

- Project-root discovery and Git-aware file indexing.
- Hidden, generated and common credential-file exclusions.
- Text search and bounded project context with prioritized guidance/manifests.
- File count, search result and context size limits.

## Phase 3 — Agent runtime

- Multi-step tool loop with an eight-call per-turn ceiling.
- Tool results are fed back into the next model request.
- Repeated identical tool-call detection.
- Bounded conversation history while preserving the system instruction.
- Project context and tool output are explicitly treated as untrusted data.

## Phase 4 — Filesystem and terminal operations

- Read and list workspace files.
- Write files with approval and a content preview.
- Exact single-occurrence text replacement with approval and before/after preview.
- Explicit file deletion approval.
- Workspace-relative path checks, symlink-boundary checks and file-size limits.
- Staged file replacement with rollback attempt if commit fails.
- Allowlisted command launch, explicit approval, 120-second timeout and bounded output.

**Security boundary:** the command allowlist is not a sandbox. An approved program and its arguments can still modify or delete project data, access the network, or launch child processes. Process-tree termination is not guaranteed. Review every command prompt. File operations have residual race-condition risks on platforms that do not provide a secure directory-handle API.

## Not yet production complete

- Native provider function calling, streaming and provider-specific adapters.
- Local model runtimes and model selection UX.
- Full unified diff/patch review, persistent undo/restore and file-operation journal.
- OS-level command sandboxing, resource limits and process-tree supervision.
- Incremental indexing, language-server integration and large-repository benchmarks.
- Release signing, installers and verified release pipeline.

## Requirements

- Rust stable toolchain.
- An API key for an OpenAI-compatible provider.

## Configure (Windows CMD)

    set VONK_API_KEY=your_api_key
    set VONK_BASE_URL=https://api.openai.com/v1
    set VONK_MODEL=gpt-4o-mini
    set VONK_TIMEOUT_SECS=90

Session transcripts are stored locally as plaintext JSON. Do not include secrets in prompts or project files exposed to the model.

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

## CI

GitHub Actions formats the code, verifies formatting, runs Clippy with warnings denied, and executes the full test suite on Linux and Windows. Do not merge until all checks pass.
