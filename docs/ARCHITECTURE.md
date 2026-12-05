# Vonk Rust Agent Architecture

**Status:** Phase 1 planning document — no implementation changes authorized yet  
**Target branch:** `rust-agent`  
**Repository:** `UkohEmmanuel1/Vonk_CLI`

## 1. Goals and constraints

Vonk will become a self-contained Rust coding-agent product distributed as one executable. The Rust implementation owns the agent runtime, provider adapters, tools, permission decisions, sessions, project context, MCP client, local HTTP server, CLI and terminal UI.

The `compat/node` and `compat/python` trees are read-only behavioral references. They must not be imported, executed, wrapped, bundled, or used as runtime dependencies. Their provider routing, model aliases, credential precedence, skills, MCP behavior, command syntax, terminal interactions and security notes inform the Rust port.

Product code must not depend on Node.js, Python, or another interpreter. Optional user-installed developer tools (for example Git, language servers, formatters and linters) may be launched as explicit integrations. Rust's standard process APIs are used for Vonk's own command execution.

## 2. Workspace and crate boundaries

The repository root becomes a Cargo workspace with four members:

| Crate | Responsibility | Depends on |
|---|---|---|
| `vonk-core` | Provider abstractions/adapters, model metadata, agent loop, tools, permissions, workspace context, sessions, config, credentials, skills and MCP | Runtime and domain libraries only |
| `vonk-server` | Local HTTP API, authentication, session orchestration and SSE event transport | `vonk-core`, Axum, Tokio |
| `vonk-tui` | Ratatui/crossterm terminal client, rendering, input and interaction state | Server client/API types; no direct core internals |
| `vonk` | Single executable, command parsing, server lifecycle and client wiring | `vonk-server`, `vonk-tui`, Clap |

Dependency direction is intentionally inward: core contains no UI or HTTP-server code. The server owns the agent runtime for a process. The plain CLI and TUI communicate with it through the same loopback HTTP API; they must not create separate agent implementations. The binary starts the server on loopback, creates a fresh random bearer token for that run, passes the token to its selected client in memory, and shuts the server down when the client exits. A future external client can use the same API after obtaining an authorized token through a deliberate pairing flow.

Use workspace-level dependency declarations and centralize versions/features in the root manifest. Keep crate APIs narrow and avoid circular dependencies. Shared API request/response/event types should live in a small server-facing module or crate only if duplication otherwise becomes material; do not move UI concepts into core.

## 3. Module plan

The requested module domains map to the following core layout:

- `providers/`: `Provider` trait, streaming event types, normalized tool calls, protocol adapters, provider registry and model presets/capabilities. Implement OpenAI-compatible chat-completions streaming first; then native Anthropic Messages and Google Generative Language adapters. Base URLs are validated and redirects disabled by default. Provider errors are sanitized; secrets and raw authorization headers never enter logs.
- `tools/`: `Tool` trait, JSON-schema input descriptions, typed tool results, permission category and implementations for file reads, directory listing, glob, grep, exact edit, write and bounded command execution. Tool execution receives an explicit workspace context and cancellation token.
- `agent/`: deterministic orchestration loop: build request, consume provider stream, collect tool calls, validate arguments, request authorization, execute tools, append bounded results and continue until completion, cancellation or iteration limit. Tool-call IDs and assistant/tool message ordering must be preserved.
- `permissions/`: ask/allow-edits/autopilot modes, per-category policy, session-scoped allow-once/allow-always/deny decisions and auditable decision events. Permission policy is evaluated by the server/core, never by a client-only UI check.
- `session/`: session state, conversation messages, tool events, cancellation, JSONL persistence, list/resume metadata and undo/redo integration points.
- `context/`: workspace root discovery, ignore-aware traversal, file excerpts, AGENTS.md and steering-file loading, context budgeting and compaction.
- `mcp/`: bounded JSON-RPC stdio client, initialize/negotiation, server configuration, tool discovery and invocation through the same permission gate as built-in tools. MCP executables are launched without a shell and only after consent. They run with the user's OS privileges and are not a sandbox.
- `skills/`: validate/import/list/enable/disable/remove local instruction documents; apply size limits and treat content as untrusted prompt material, not executable code.
- `config/`: versioned settings, provider/model selection, environment overrides, credential-store abstraction, OS keyring backend and restricted-permission file fallback.
- `server/`: core-facing orchestration façade and event publication interfaces needed by the server, without Axum types leaking into core.
- `tui/`: no implementation in core; TUI rendering and interaction belongs in `vonk-tui`. The named module can hold shared terminal-independent view models only if required.
- `server/` in `vonk-server`: Axum routes, per-run token middleware, loopback binding, SSE streams, request limits, graceful shutdown and API error mapping.

The executable crate wires CLI commands and starts the server/client lifecycle. The server binds explicitly to `127.0.0.1` (not `0.0.0.0` or a wildcard IPv6 address), generates a cryptographically random per-run token, compares tokens safely, and does not expose credentials in events or diagnostics.

## 4. Initial crate choices

Use the following preferred ecosystem, with versions pinned centrally and reviewed for MSRV and cross-compilation:

- Async/runtime: `tokio` with only required features; `tokio-util` for cancellation.
- HTTP/provider transport: `reqwest` with `rustls-tls`, streaming and JSON; disable default features that select native TLS/OpenSSL. `axum` and `tower-http` for the local server.
- Serialization/config: `serde`, `serde_json`, `toml`; JSONL for session records.
- CLI/TUI: `clap` derive, `ratatui`, `crossterm`.
- Errors/diagnostics: `thiserror` for domain errors, `anyhow` at executable boundaries, `tracing` and a redacting subscriber configuration.
- Workspace/file operations: `ignore` for gitignore-aware walking, `globset` or equivalent for glob matching, `regex` for grep, `similar` for unified diffs.
- Credentials: `keyring` behind a small abstraction; fallback file storage uses atomic writes, restrictive Unix permissions (0600 files / 0700 directory), and platform-appropriate Windows ACL expectations.
- Testing: `tempfile`, mock HTTP/provider transports, deterministic fake providers, and platform-gated filesystem/process tests.

Avoid OpenSSL and native C dependencies where possible. Before adopting a crate, verify supported target triples, MSRV, licensing, maintenance status and whether it introduces a native build dependency.

## 5. Tool and workspace safety model

All file tools resolve paths relative to a canonical workspace root. Reject absolute paths, parent traversal, and symlink resolution that escapes the root. Do not rely on string-prefix checks for containment. Re-check canonical targets immediately before mutation to reduce time-of-check/time-of-use exposure. Define explicit behavior for nonexistent write targets and symlinked parent directories.

File reads and search are read-category tools. File edits/writes are write-category tools. Process execution is execute-category. Exact replacement must fail closed when the old text is absent or matches more than once; successful edits return a unified diff. Writes should be atomic where practical.

The command tool receives an explicit workspace working directory, bounded timeout, cancellation, output byte limits and safe termination behavior. Display the full command and working directory before authorization. Never invoke a shell implicitly: use platform-specific process argument handling and document shell semantics if a shell command is explicitly requested. Allowlist/denylist checks are additional policy, not a substitute for user consent.

No tool or MCP result is trusted as instructions. Tool output is data returned to the model and is bounded before entering context. Provider errors and diagnostics must not include API keys, authorization headers, or secret-bearing request dumps.

## 6. Provider contract and model capabilities

The provider abstraction should expose a streaming completion operation that yields normalized events (text deltas, tool-call start/argument deltas, usage, finish reason and sanitized errors). Tool-call assembly and protocol-specific parsing remain inside adapters.

Model presets carry at least:
- `supports_tools`
- `supports_streaming_tools`
- `context_window`

A model lacking tool support remains usable in chat-only mode; the UI must state this rather than silently attempting tool execution. OpenAI-compatible routing covers compatible services through explicit provider endpoint configuration. Native Anthropic and Google adapters are separate because their request/stream/tool schemas differ. Do not assume that every model exposed by a provider supports tools or streaming tools.

## 7. Sessions, snapshots and context lifecycle

Persist sessions as append-only JSONL records with schema/version fields. Handle truncated final records safely and never load unbounded files into memory. Session resume reconstructs the transcript and tool history.

Before a modifying agent turn, capture a recoverable workspace snapshot that does not alter the user's current branch, index or working tree metadata. The implementation choice (shadow Git object/ref versus content-addressed filesystem snapshot) remains open pending a prototype and tests. Undo/redo must restore file bytes and existence state for created, modified and deleted files; it must not overwrite unrelated user changes made after the snapshot without detecting a conflict.

Load project guidance from `AGENTS.md`, `.vonk/steering/*.md` and global `~/.vonk/steering/*.md`. Respect `.gitignore` and `.vonkignore`, apply file-size and total-context limits, and avoid reading likely secrets/binary files by default. Compaction should trigger near 80% of the selected model's context window, preserve the system prompt and recent turns, retain concise key-file state, and emit a visible compaction event.

## 8. Compatibility and behavior parity

Treat the compatibility clients as specifications, not libraries. Record every existing command, flag, provider, model alias, credential source/precedence, skill operation, MCP operation, keyboard binding and plain-mode behavior in `docs/PARITY.md` during the dedicated parity phase.

Known behaviors to verify include:
- provider selection and example model IDs, including Hugging Face aliases and OpenCode's separate Big Pickle route;
- environment-variable credentials taking precedence over saved credentials;
- `vonk chat --plain`, repeatable `--file`, `--provider`, `--model`, `--temperature` and `--max-tokens`;
- `login`, `logout`, `use`, `status`, `connect`, `models`, skills and explicit stdio MCP commands;
- green/amber visual identity, command palette, F2 model picker, F3 provider connect, Esc cancellation and Ctrl+D exit.

The Rust product will replace the old plaintext credential behavior with keyring-first storage and a protected fallback. Parity does not mean preserving insecure storage or unsafe behavior.

## 9. Build, compatibility and release policy

- Workspace edition: **2021** for the first migration, matching the existing Rust crate and minimizing unrelated migration churn.
- MSRV: **Rust 1.85.0**, pinned in `rust-toolchain.toml` and declared with `rust-version`; raise only through an explicit compatibility decision.
- Targets: Linux x86_64/aarch64, macOS x86_64/aarch64 and Windows x86_64.
- Release profile: `lto = "thin"`, `codegen-units = 1`, `strip = true`, `panic = "abort"` where safe. Tests and debug builds retain useful diagnostics.
- Core begins with `#![forbid(unsafe_code)]`. No unsafe code elsewhere without a documented rationale and explicit owner approval.
- Each phase must pass `cargo fmt --check`, `cargo build`, `cargo clippy -- -D warnings` and `cargo test` before it is considered complete.
- Release CI adds `cargo audit` and cross-platform build/test jobs. The binary must not require Node, Python, OpenSSL or an interpreter at runtime.

## 10. Phased delivery

1. **Agent core:** workspace split, provider streaming/tool-call contract, OpenAI-compatible adapter, model capability metadata, tool abstractions and implementations, agent loop and deterministic acceptance tests.
2. **Permissions and safety:** permission modes, category policy, path confinement, command review/allowlists and adversarial path tests.
3. **Undo and snapshots:** workspace snapshots, diff, undo/redo and exact restoration tests.
4. **Context and sessions:** guidance discovery, ignore rules, JSONL persistence/resume and compaction.
5. **Compatibility port:** providers/presets, auth commands, skills and stdio MCP; complete `docs/PARITY.md`.
6. **TUI:** Ratatui client, streaming transcript, diffs, permission prompts, palette, model/provider selectors and plain-mode support.
7. **Differentiators:** spec workflow, hooks, bounded diagnostics retry and custom agents/subagents.
8. **Release:** CI matrix, audit, release artifacts/checksums, installation docs and README/roadmap migration. Removing `compat/` is a separate proposal/commit requiring owner approval.

Each phase is delivered as a small reviewable commit on `rust-agent`. At phase completion, report what is implemented, TODOs and unresolved assumptions, then stop for approval before proceeding.

## 11. Open assumptions and decisions

- The local server is an internal process boundary in the initial single-binary product; the first release does not promise a separately installable daemon or remote network access.
- The per-run token is generated at startup and passed only to the in-process client. A future external client requires a deliberate secure pairing mechanism; do not persist or print the token.
- The provider registry should support configurable OpenAI-compatible base URLs while preventing accidental credential forwarding to arbitrary hosts. Custom endpoints are user configuration and require explicit trust.
- Shell execution semantics need a cross-platform decision: the safest default is direct executable plus argument vector; an explicitly requested shell mode must be separately permission-gated and documented for Windows versus Unix.
- Snapshot storage backend is not selected yet; it must preserve uncommitted user work without touching the active Git index or branch.
- The exact model catalog is provider-controlled and mutable. Presets are examples with capability metadata, not guarantees of current availability.
- The existing Rust crate's `colored` and `dirs` dependencies may be replaced during workspace extraction after checking their current usage. No code changes are included in this phase.

## 12. Phase 1 acceptance focus

Phase 1 must prove the core loop with a deterministic mock provider: read a workspace file, request an exact edit, execute it through the tool interface, receive the result, and finish naturally. A separate test must prove ambiguous edit matches fail without modifying the file. Streaming parser tests must cover fragmented text and fragmented tool-call arguments. Provider tests must ensure credentials are never included in diagnostics.

This document records architecture and assumptions only. No Rust implementation, dependency migration, compatibility-client modification, CI change or release change is authorized by Phase 1 planning.
