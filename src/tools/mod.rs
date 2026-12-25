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
    ReplaceInFile { path: String, old_text: String, new_text: String },
    DeleteFile { path: String },
    ListFiles { path: Option<String> },
    RunCommand { program: String, args: Vec<String> },
}

pub fn parse_tool_call(text: &str) -> Result<Option<ToolCall>> {
    let Some(start) = text.find("<vonk_tool>") else { return Ok(None) };
    let Some(end) = text[start..].find("</vonk_tool>") else { anyhow::bail!("incomplete tool-call envelope"); };
    let json = &text[start + "<vonk_tool>".len()..start + end];
    Ok(Some(serde_json::from_str(json).context("invalid Vonk tool-call JSON")?))
}

fn relative_path(value: &str) -> Result<&Path> {
    let path = Path::new(value);
    if path.as_os_str().is_empty() || path.is_absolute() || value.contains('\\')
        || value.as_bytes().get(1) == Some(&b':')
        || path.components().any(|p| !matches!(p, Component::Normal(_) | Component::CurDir))
    { anyhow::bail!("absolute paths and parent traversal are not allowed"); }
    Ok(path)
}

fn resolve_existing(root: &Path, relative: &str) -> Result<PathBuf> {
    let path = root.join(relative_path(relative)?);
    let canonical = path.canonicalize().with_context(|| format!("resolve {}", path.display()))?;
    if !canonical.starts_with(root) { anyhow::bail!("path escapes the workspace"); }
    Ok(canonical)
}

fn resolve_write_target(root: &Path, relative: &str) -> Result<PathBuf> {
    let target = root.join(relative_path(relative)?);
    let parent = target.parent().context("target has no parent directory")?;
    if parent.exists() && !parent.canonicalize()?.starts_with(root) {
        anyhow::bail!("write parent escapes the workspace");
    }
    if target.exists() {
        let canonical = target.canonicalize()?;
        if !canonical.starts_with(root) || !canonical.is_file() {
            anyhow::bail!("write target must be a regular file inside the workspace");
        }
    }
    Ok(target)
}

fn replace_exactly_once(original: &str, old: &str, new: &str) -> Result<String> {
    if old.is_empty() { anyhow::bail!("old_text cannot be empty"); }
    let mut matches = original.match_indices(old);
    let (index, _) = matches.next().context("old_text was not found")?;
    if matches.next().is_some() { anyhow::bail!("old_text occurs more than once; provide a larger unique context"); }
    let mut output = String::with_capacity(original.len() - old.len() + new.len());
    output.push_str(&original[..index]);
    output.push_str(new);
    output.push_str(&original[index + old.len()..]);
    if output.len() > MAX_READ_BYTES as usize { anyhow::bail!("updated file exceeds the 256 KiB limit"); }
    Ok(output)
}

fn write_atomically(target: &Path, content: &str) -> Result<()> {
    let temp = target.with_file_name(format!(".vonk-{}-{}.tmp", std::process::id(), unique_suffix()));
    fs::OpenOptions::new().write(true).create_new(true).open(&temp).context("create temporary file")?;
    if let Err(error) = fs::write(&temp, content) {
        let _ = fs::remove_file(&temp);
        return Err(error).context("write temporary file");
    }
    let backup = target.with_file_name(format!(".vonk-{}-{}.bak", std::process::id(), unique_suffix()));
    let had_target = target.exists();
    if had_target {
        if let Err(error) = fs::rename(target, &backup) {
            let _ = fs::remove_file(&temp);
            return Err(error).context("stage previous file");
        }
    }
    if let Err(error) = fs::rename(&temp, target) {
        let _ = fs::remove_file(&temp);
        if had_target { let _ = fs::rename(&backup, target); }
        return Err(error).context("commit write; rollback attempted");
    }
    if had_target { fs::remove_file(backup).context("remove backup file")?; }
    Ok(())
}

pub async fn execute(call: ToolCall, root: &Path) -> Result<String> {
    let root = root.canonicalize().context("resolve workspace root")?;
    match call {
        ToolCall::ReadFile { path } => {
            let target = resolve_existing(&root, &path)?;
            if !target.is_file() { anyhow::bail!("read_file only supports regular files"); }
            if target.metadata()?.len() > MAX_READ_BYTES { anyhow::bail!("file exceeds 256 KiB read limit"); }
            fs::read_to_string(target).context("file is not valid UTF-8")
        }
        ToolCall::ListFiles { path } => {
            let target = resolve_existing(&root, &path.unwrap_or_else(|| ".".into()))?;
            if !target.is_dir() { anyhow::bail!("list_files expects a directory"); }
            let mut names = fs::read_dir(target)?.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|name| !is_sensitive_name(name)).collect::<Vec<_>>();
            names.sort();
            Ok(names.into_iter().take(200).collect::<Vec<_>>().join("\n"))
        }
        ToolCall::WriteFile { path, content } => {
            if content.len() > MAX_READ_BYTES as usize { anyhow::bail!("write content exceeds 256 KiB limit"); }
            let target = resolve_write_target(&root, &path)?;
            let relative = target.strip_prefix(&root).unwrap_or(&target).display().to_string();
            let preview = content.lines().take(12).collect::<Vec<_>>().join("\n");
            if !approve(&format!("Write {relative} ({} bytes)?\nPreview:\n{preview}", content.len()))? {
                return Ok("User denied the file write.".into());
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
                if !parent.canonicalize()?.starts_with(&root) { anyhow::bail!("write parent escapes workspace"); }
            }
            write_atomically(&target, &content)?;
            Ok(format!("Wrote {relative}"))
        }
        ToolCall::ReplaceInFile { path, old_text, new_text } => {
            let target = resolve_existing(&root, &path)?;
            if !target.is_file() || target.metadata()?.len() > MAX_READ_BYTES {
                anyhow::bail!("replace_in_file requires a regular file no larger than 256 KiB");
            }
            let original = fs::read_to_string(&target).context("file is not valid UTF-8")?;
            let updated = replace_exactly_once(&original, &old_text, &new_text)?;
            let relative = target.strip_prefix(&root).unwrap_or(&target).display().to_string();
            if !approve(&format!("Replace one exact occurrence in {relative}?\n--- old ---\n{}\n--- new ---\n{}",
                old_text.lines().take(8).collect::<Vec<_>>().join("\n"),
                new_text.lines().take(8).collect::<Vec<_>>().join("\n")))? {
                return Ok("User denied the file replacement.".into());
            }
            if fs::read_to_string(&target)? != original { anyhow::bail!("file changed during approval; edit cancelled"); }
            write_atomically(&target, &updated)?;
            Ok(format!("Updated {relative}"))
        }
        ToolCall::DeleteFile { path } => {
            let target = resolve_existing(&root, &path)?;
            if !target.is_file() { anyhow::bail!("delete_file only supports regular files"); }
            let relative = target.strip_prefix(&root).unwrap_or(&target).display().to_string();
            if !approve(&format!("Permanently delete {relative}? This cannot be undone."))? {
                return Ok("User denied the deletion.".into());
            }
            if target.canonicalize()? != target { anyhow::bail!("target changed during approval; deletion cancelled"); }
            fs::remove_file(&target).with_context(|| format!("delete {relative}"))?;
            Ok(format!("Deleted {relative}"))
        }
        ToolCall::RunCommand { program, args } => {
            if !ALLOWED_PROGRAMS.contains(&program.as_str()) { anyhow::bail!("program is not on Vonk's command allowlist: {program}"); }
            let display_args = args.iter().map(|arg| arg.chars().filter(|c| !c.is_control()).collect::<String>()).collect::<Vec<_>>().join(" ");
            if !approve(&format!("Run command: {program} {display_args}? (timeout: {}s)", COMMAND_TIMEOUT.as_secs()))? {
                return Ok("User denied the command.".into());
            }
            let mut command = Command::new(&program);
            command.args(&args).current_dir(&root).stdin(Stdio::null()).kill_on_drop(true);
            let output = match timeout(COMMAND_TIMEOUT, command.output()).await {
                Ok(result) => result.with_context(|| format!("start {program}"))?,
                Err(_) => anyhow::bail!("command timed out after {} seconds and was terminated", COMMAND_TIMEOUT.as_secs()),
            };
            let mut combined = String::from_utf8_lossy(&output.stdout).into_owned();
            if !output.stderr.is_empty() { combined.push_str("\n[stderr]\n"); combined.push_str(&String::from_utf8_lossy(&output.stderr)); }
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

fn is_sensitive_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with(".env") || matches!(lower.as_str(), "id_rsa" | "id_ed25519" | "credentials.json"
        | "secrets.json" | ".npmrc" | ".pypirc" | ".netrc")
        || matches!(Path::new(name).extension().and_then(|v| v.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),
            "pem" | "key" | "p12" | "pfx" | "jks")
}

fn unique_suffix() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos()).unwrap_or_default()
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
    fn exact_replacement_requires_one_unique_match() {
        assert_eq!(replace_exactly_once("alpha beta", "beta", "gamma").unwrap(), "alpha gamma");
        assert!(replace_exactly_once("same same", "same", "new").is_err());
        assert!(replace_exactly_once("unchanged", "missing", "new").is_err());
        assert!(replace_exactly_once("text", "", "new").is_err());
    }

    #[test]
    fn atomic_write_replaces_existing_file() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("file.txt");
        fs::write(&path, "before").unwrap();
        write_atomically(&path, "after").unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "after");
    }

    #[tokio::test]
    async fn reads_lists_and_rejects_workspace_escape() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("ok.txt"), "hello").unwrap();
        fs::write(dir.path().join(".env"), "secret").unwrap();
        let value = execute(ToolCall::ReadFile { path: "ok.txt".into() }, dir.path()).await.unwrap();
        assert_eq!(value, "hello");
        let names = execute(ToolCall::ListFiles { path: None }, dir.path()).await.unwrap();
        assert!(names.contains("ok.txt"));
        assert!(!names.contains(".env"));
        assert!(execute(ToolCall::ReadFile { path: "../outside".into() }, dir.path()).await.is_err());
    }

    #[tokio::test]
    async fn rejects_non_allowlisted_commands() {
        let dir = tempdir().unwrap();
        assert!(execute(ToolCall::RunCommand { program: "sh".into(), args: vec![] }, dir.path()).await.is_err());
    }

    #[test]
    fn parses_tool_envelopes() {
        assert!(parse_tool_call("normal answer").unwrap().is_none());
        assert!(parse_tool_call("<vonk_tool>{bad}</vonk_tool>").is_err());
        assert!(parse_tool_call("<vonk_tool>{\"tool\":\"delete_file\",\"arguments\":{\"path\":\"a.txt\"}}</vonk_tool>").unwrap().is_some());
    }
}
