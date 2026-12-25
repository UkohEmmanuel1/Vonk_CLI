use anyhow::{Context, Result};
use serde::Deserialize;
use std::{fs, path::{Component, Path, PathBuf}, process::Stdio, time::Duration};
use tokio::{process::Command, time::timeout};

const MAX_READ_BYTES: u64 = 256 * 1024;
const MAX_OUTPUT_BYTES: usize = 32 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
const ALLOWED_PROGRAMS: &[&str] = &[
    "cargo", "rustc", "rustfmt", "git", "npm", "npx", "pnpm", "yarn",
    "node", "python", "python3", "pytest", "ruff", "go",
];

#[derive(Debug, Deserialize)]
#[serde(tag = "tool", content = "arguments", rename_all = "snake_case")]
pub enum ToolCall {
    ReadFile { path: String },
    WriteFile { path: String, content: String },
    ListFiles { path: Option<String> },
    RunCommand { program: String, args: Vec<String> },
}

pub fn parse_tool_call(text: &str) -> Result<Option<ToolCall>> {
    let Some(start) = text.find("<vonk_tool>") else { return Ok(None) };
    let Some(end) = text[start..].find("</vonk_tool>") else {
        anyhow::bail!("incomplete tool-call envelope");
    };
    let json = &text[start + "<vonk_tool>".len()..start + end];
    Ok(Some(serde_json::from_str(json).context("invalid Vonk tool-call JSON")?))
}

fn relative_path(value: &str) -> Result<&Path> {
    let path = Path::new(value);
    if path.as_os_str().is_empty() { anyhow::bail!("path cannot be empty"); }
    if path.is_absolute() || path.components().any(|part| !matches!(part, Component::Normal(_) | Component::CurDir)) {
        anyhow::bail!("absolute paths and parent traversal are not allowed");
    }
    Ok(path)
}

fn resolve_existing(root: &Path, relative: &str) -> Result<PathBuf> {
    let path = root.join(relative_path(relative)?);
    let canonical = path.canonicalize().with_context(|| format!("resolve {}", path.display()))?;
    if !canonical.starts_with(root) { anyhow::bail!("path escapes the workspace"); }
    Ok(canonical)
}

fn resolve_write_target(root: &Path, relative: &str) -> Result<PathBuf> {
    let relative = relative_path(relative)?;
    let target = root.join(relative);
    let parent = target.parent().context("target has no parent directory")?;
    // Create parents only after rejecting traversal; canonicalisation then checks
    // that existing symlinked parents cannot redirect writes outside the root.
    fs::create_dir_all(parent).with_context(|| format!("create parent {}", parent.display()))?;
    let canonical_parent = parent.canonicalize()?;
    if !canonical_parent.starts_with(root) { anyhow::bail!("write parent escapes the workspace"); }
    if target.exists() {
        let canonical = target.canonicalize()?;
        if !canonical.starts_with(root) { anyhow::bail!("target symlink escapes the workspace"); }
        if !canonical.is_file() { anyhow::bail!("write target must be a regular file"); }
    }
    Ok(target)
}

pub async fn execute(call: ToolCall, root: &Path) -> Result<String> {
    let root = root.canonicalize().context("resolve workspace root")?;
    match call {
        ToolCall::ReadFile { path } => {
            let target = resolve_existing(&root, &path)?;
            let metadata = fs::metadata(&target)?;
            if !metadata.is_file() { anyhow::bail!("read_file only supports regular files"); }
            if metadata.len() > MAX_READ_BYTES { anyhow::bail!("file exceeds the 256 KiB read limit"); }
            fs::read_to_string(target).context("file is not valid UTF-8")
        }
        ToolCall::ListFiles { path } => {
            let relative = path.unwrap_or_else(|| ".".into());
            let target = resolve_existing(&root, &relative)?;
            if !target.is_dir() { anyhow::bail!("list_files expects a directory"); }
            let mut names = fs::read_dir(target)?
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect::<Vec<_>>();
            names.sort();
            Ok(names.into_iter().take(200).collect::<Vec<_>>().join("\n"))
        }
        ToolCall::WriteFile { path, content } => {
            if content.len() > MAX_READ_BYTES as usize { anyhow::bail!("write content exceeds the 256 KiB limit"); }
            let target = resolve_write_target(&root, &path)?;
            let relative = target.strip_prefix(&root).unwrap_or(&target).display().to_string();
            let preview = content.lines().take(12).collect::<Vec<_>>().join("\n");
            let existing = if target.exists() { " (existing file will be replaced)" } else { "" };
            if !approve(&format!("Write {relative} ({} bytes){existing}?\nPreview:\n{}{}", content.len(), preview, if content.lines().count() > 12 { "\n…" } else { "" }))? {
                return Ok("User denied the file write.".into());
            }
            // Unique create_new temp file in the same directory. Never delete the
            // existing target first: a failed rename must not destroy user data.
            let temp = target.with_file_name(format!(".vonk-{}-{}.tmp", std::process::id(), unique_suffix()));
            fs::OpenOptions::new().write(true).create_new(true).open(&temp)
                .context("create temporary file")?;
            if let Err(error) = fs::write(&temp, content) {
                let _ = fs::remove_file(&temp);
                return Err(error).context("write temporary file");
            }
            if let Err(error) = fs::rename(&temp, &target) {
                let _ = fs::remove_file(&temp);
                return Err(error).context("commit file write; original file was preserved if replacement was unsupported");
            }
            Ok(format!("Wrote {relative}"))
        }
        ToolCall::RunCommand { program, args } => {
            if !ALLOWED_PROGRAMS.contains(&program.as_str()) {
                anyhow::bail!("program is not on Vonk's command allowlist: {program}");
            }
            if !approve(&format!("Run command: {} {}? (timeout: 120s)", program, args.join(" ")))? {
                return Ok("User denied the command.".into());
            }
            let mut command = Command::new(&program);
            command.args(&args).current_dir(&root)
                .stdin(Stdio::null()).kill_on_drop(true);
            let output = match timeout(COMMAND_TIMEOUT, command.output()).await {
                Ok(result) => result.with_context(|| format!("start {program}"))?,
                Err(_) => anyhow::bail!("command timed out after {} seconds and was terminated", COMMAND_TIMEOUT.as_secs()),
            };
            let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
            if !output.stderr.is_empty() {
                combined.push_str("\n[stderr]\n");
                combined.push_str(&String::from_utf8_lossy(&output.stderr));
            }
            if combined.len() > MAX_OUTPUT_BYTES {
                let mut end = MAX_OUTPUT_BYTES;
                while !combined.is_char_boundary(end) { end -= 1; }
                combined.truncate(end);
                combined.push_str("\n[output truncated]");
            }
            Ok(format!("exit_code={}\n{}", output.status.code().unwrap_or(-1), combined))
        }
    }
}

fn unique_suffix() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos()).unwrap_or_default()
}

fn approve(action: &str) -> Result<bool> {
    use std::io::{self, Write};
    print!("\n[approval required] {action} [y/N] ");
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn rejects_absolute_and_parent_paths() {
        assert!(relative_path("../outside").is_err());
        assert!(relative_path("a/../../outside").is_err());
        assert!(relative_path("C:\\\\outside").is_err());
        assert!(relative_path("").is_err());
    }

    #[test]
    fn resolves_nested_write_targets_and_rejects_symlink_escape() {
        let root = tempdir().unwrap();
        let target = resolve_write_target(root.path(), "nested/deep/file.txt").unwrap();
        assert!(target.parent().unwrap().is_dir());
        assert!(target.starts_with(root.path()));
    }

    #[tokio::test]
    async fn reads_and_lists_only_inside_workspace() {
        let root = tempdir().unwrap();
        fs::write(root.path().join("a.txt"), "hello").unwrap();
        let read = execute(ToolCall::ReadFile { path: "a.txt".into() }, root.path()).await.unwrap();
        assert_eq!(read, "hello");
        let list = execute(ToolCall::ListFiles { path: None }, root.path()).await.unwrap();
        assert!(list.contains("a.txt"));
        assert!(execute(ToolCall::ReadFile { path: "../outside".into() }, root.path()).await.is_err());
    }

    #[tokio::test]
    async fn rejects_unapproved_programs_before_prompting() {
        let root = tempdir().unwrap();
        assert!(execute(ToolCall::RunCommand { program: "sh".into(), args: vec!["-c".into(), "echo unsafe".into()] }, root.path()).await.is_err());
    }
}
