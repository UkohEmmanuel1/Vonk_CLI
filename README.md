# Vonk

Vonk is a local-first Rust coding-agent foundation for the terminal.

## Phase 1–2 foundation

The Rust CLI now separates configuration, model-provider access, session persistence, and workspace discovery. The first provider adapter uses the OpenAI-compatible Chat Completions API. Workspace indexing respects Git ignore rules, skips common generated directories, avoids common credential files, and bounds file scanning and context output.

### Requirements

- Rust stable toolchain
- A provider API key exposed as an environment variable

### Configure (Windows CMD)

```cmd
set VONK_API_KEY=your_api_key
set VONK_BASE_URL=https://api.openai.com/v1
set VONK_MODEL=gpt-4o-mini
```

### Commands

```cmd
cargo run -- doctor
cargo run -- workspace .
cargo run -- search "TODO" --path .
cargo run -- context .
cargo run -- run "Explain this project"
cargo run -- chat
cargo run -- sessions
cargo run -- resume SESSION_ID
cargo test
```

Session data is stored under the operating system's local application-data directory in `vonk/sessions`. Provider credentials are read from environment variables and are not written to session files.

**Security note:** workspace context is project data, not trusted instruction. Review context before sharing it with a remote model. This initial foundation does not execute shell commands or modify project files.
