use anyhow::{Context, Result};
use serde::Deserialize;
use std::{fs, path::{Path, PathBuf}, process::Command};

const MAX_READ_BYTES: u64 = 256 * 1024;
const MAX_OUTPUT_BYTES: usize = 32 * 1024;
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

fn resolve_existing(root: &Path, relative: &str) -> Result<PathBuf> {
    let path = root.join(relative);
    let canonical = path.canonicalize().with_context(|| format!("resolve {}", path.display()))?;
    if !canonical.starts_with(root) { anyhow::bail!("path escapes the workspace"); }
    Ok(canonical)
}

fn resolve_write_target(root: &Path, relative: &str) -> Result<PathBuf> {
    let path = Path::new(relative);
    if path.is_absolute() { anyhow::bail!("absolute paths are not allowed"); }
    if path.components().any(|part| matches!(part, std::path::Component::ParentDir | std::path::Component::RootDir | std::path::Component::Prefix(_))) {
        anyhow::bail!("parent traversal and absolute paths are not allowed");
    }
    let target = root.join(path);
    let parent = target.parent().context("target has no parent directory")?;
    let canonical_parent = parent.canonicalize().with_context(|| format!("resolve parent {}", parent.display()))?;
    if !canonical_parent.starts_with(root) { anyhow::bail!("path escapes the workspace"); }
    if target.exists() {
        let canonical = target.canonicalize()?;
        if !canonical.starts_with(root) { anyhow::bail!("target symlink escapes the workspace"); }
    }
    Ok(target)
}

pub fn execute(call: ToolCall, root: &Path) -> Result<String> {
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
            let target = resolve_write_target(&root, &path)?;
            if content.len() > MAX_READ_BYTES as usize { anyhow::bail!("write content exceeds the 256 KiB limit"); }
            if !approve(&format!("Write {} ({} bytes)?", target.display(), content.len()))? {
                return Ok("User denied the file write.".into());
            }
            if let Some(parent) = target.parent() { fs::create_dir_all(parent)?; }
            let temp = target.with_extension(format!("vonk-{}.tmp", std::process::id()));
            fs::write(&temp, content)?;
            if target.exists() { fs::remove_file(&target)?; }
            fs::rename(&temp, &target).context("commit file write")?;
            Ok(format!("Wrote {}", target.strip_prefix(&root).unwrap_or(&target).display()))
        }
        ToolCall::RunCommand { program, args } => {
            if !ALLOWED_PROGRAMS.contains(&program.as_str()) {
                anyhow::bail!("program is not on Vonk's command allowlist: {program}");
            }
            if !approve(&format!("Run command: {} {}?", program, args.join(" ")))? {
                return Ok("User denied the command.".into());
            }
            let output = Command::new(&program).args(&args).current_dir(&root).output()
                .with_context(|| format!("start {program}"))?;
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

fn approve(action: &str) -> Result<bool> {
    use std::io::{self, Write};
    print!("\n[approval required] {action} [y/N] ");
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes"))
}
