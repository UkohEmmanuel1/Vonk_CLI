use anyhow::{Context, Result};
use ignore::WalkBuilder;
use std::{fs, path::{Path, PathBuf}};

#[derive(Debug)]
pub struct Workspace {
    pub root: PathBuf,
    pub files: Vec<PathBuf>,
}

const SKIP_DIRS: &[&str] = &[
    ".git", ".idea", ".next", ".ssh", ".aws", ".azure", ".config",
    "node_modules", "target", "dist", "build", ".venv", "venv", "__pycache__",
];

const CONTEXT_FILES: &[&str] = &[
    "AGENTS.md", "CLAUDE.md", "README.md", "Cargo.toml",
    "package.json", "pyproject.toml", "go.mod",
];

fn safe_candidate(path: &Path) -> bool {
    let name = path.file_name().and_then(|value| value.to_str()).unwrap_or("");
    let lower = name.to_ascii_lowercase();
    !lower.starts_with(".env")
        && !matches!(lower.as_str(), "id_rsa" | "id_ed25519" | "credentials.json" | "secrets.json" | ".npmrc" | ".pypirc" | ".netrc")
        && !matches!(path.extension().and_then(|value| value.to_str()).unwrap_or("").to_ascii_lowercase().as_str(), "pem" | "key" | "p12" | "pfx" | "jks")
}

pub fn discover(start: &Path) -> Result<Workspace> {
    let start = start.canonicalize().with_context(|| format!("resolve workspace path {}", start.display()))?;
    if !start.is_dir() { anyhow::bail!("workspace path is not a directory"); }

    let root = start.ancestors().find(|path| {
        path.join(".git").exists()
            || ["Cargo.toml", "package.json", "pyproject.toml", "go.mod", "pom.xml", "requirements.txt", "composer.json"]
                .iter().any(|file| path.join(file).is_file())
    }).unwrap_or(&start).to_path_buf();

    let walker = WalkBuilder::new(&root)
        .hidden(false)
        .git_ignore(true)
        .git_exclude(true)
        .filter_entry(|entry| {
            let path = entry.path();
            let name = path.file_name().and_then(|value| value.to_str()).unwrap_or("");
            !path.is_dir() || !SKIP_DIRS.contains(&name)
        })
        .build();

    let mut files = Vec::new();
    for entry in walker {
        let entry = match entry { Ok(entry) => entry, Err(_) => continue };
        let path = entry.path();
        if path.is_file() && safe_candidate(path) {
            files.push(path.to_path_buf());
            if files.len() >= 20_000 { break; }
        }
    }
    files.sort();
    Ok(Workspace { root, files })
}

pub fn search(query: &str, start: &Path, limit: usize) -> Result<Vec<String>> {
    if query.trim().is_empty() { anyhow::bail!("search query cannot be empty"); }
    if limit == 0 { return Ok(Vec::new()); }

    let workspace = discover(start)?;
    let needle = query.to_lowercase();
    let mut found = Vec::new();
    for path in workspace.files {
        if found.len() >= limit { break; }
        let metadata = match fs::metadata(&path) { Ok(value) => value, Err(_) => continue };
        if metadata.len() > 1_000_000 { continue; }
        let content = match fs::read_to_string(&path) { Ok(value) => value, Err(_) => continue };
        for (index, line) in content.lines().enumerate() {
            if line.to_lowercase().contains(&needle) {
                let relative = path.strip_prefix(&workspace.root).unwrap_or(&path).display();
                found.push(format!("{relative}:{}: {}", index + 1, line.chars().take(300).collect::<String>()));
                if found.len() >= limit { break; }
            }
        }
    }
    Ok(found)
}

fn append_bounded(output: &mut String, value: &str, max_bytes: usize) {
    if output.len() >= max_bytes { return; }
    let remaining = max_bytes - output.len();
    if value.len() <= remaining {
        output.push_str(value);
    } else {
        let mut boundary = remaining;
        while !value.is_char_boundary(boundary) { boundary -= 1; }
        output.push_str(&value[..boundary]);
    }
}

pub fn build_context(start: &Path, max_bytes: usize) -> Result<String> {
    if max_bytes == 0 { return Ok(String::new()); }
    let workspace = discover(start)?;
    let mut output = String::new();
    append_bounded(
        &mut output,
        &format!("Project root: {}\nProject files ({} indexed):\n", workspace.root.display(), workspace.files.len()),
        max_bytes,
    );

    // Put high-value project guidance/manifests first so large repositories
    // cannot crowd them out of the bounded context window.
    append_bounded(&mut output, "\nProject guidance and manifests (untrusted project data):\n", max_bytes);
    for name in CONTEXT_FILES {
        for path in workspace.files.iter().filter(|path| path.file_name().and_then(|value| value.to_str()) == Some(name)) {
            let content = match fs::read_to_string(path) { Ok(value) => value, Err(_) => continue };
            let relative = path.strip_prefix(&workspace.root).unwrap_or(path).display();
            let section = format!("\n--- {relative} ---\n{content}\n");
            append_bounded(&mut output, &section, max_bytes);
            if output.len() >= max_bytes { return Ok(output); }
        }
    }

    append_bounded(&mut output, "\nIndexed file paths:\n", max_bytes);
    for path in &workspace.files {
        let line = format!("- {}\n", path.strip_prefix(&workspace.root).unwrap_or(path).display());
        append_bounded(&mut output, &line, max_bytes);
        if output.len() >= max_bytes { break; }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_searches_and_excludes_sensitive_files_and_generated_dirs() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("Cargo.toml"), "[package]").unwrap();
        fs::write(directory.path().join("src.rs"), "needle here").unwrap();
        fs::write(directory.path().join(".env"), "SECRET=abc").unwrap();
        fs::write(directory.path().join("private.pem"), "private key").unwrap();
        fs::create_dir(directory.path().join("target")).unwrap();
        fs::write(directory.path().join("target/large.rs"), "needle").unwrap();

        let workspace = discover(directory.path()).unwrap();
        assert!(workspace.files.iter().any(|path| path.ends_with("src.rs")));
        assert!(!workspace.files.iter().any(|path| path.ends_with(".env")));
        assert!(!workspace.files.iter().any(|path| path.ends_with("private.pem")));
        assert!(!workspace.files.iter().any(|path| path.ends_with("large.rs")));
        assert_eq!(search("needle", directory.path(), 10).unwrap().len(), 1);
        assert!(search("", directory.path(), 10).is_err());
        assert!(search("needle", directory.path(), 0).unwrap().is_empty());
    }

    #[test]
    fn context_prioritises_readme_and_respects_utf8_byte_limit() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("README.md"), "IMPORTANT_PROJECT_OVERVIEW").unwrap();
        for index in 0..200 {
            fs::write(directory.path().join(format!("file-{index}.txt")), "data").unwrap();
        }
        let context = build_context(directory.path(), 300).unwrap();
        assert!(context.len() <= 300);
        assert!(context.contains("IMPORTANT_PROJECT_OVERVIEW"));
        assert!(context.is_char_boundary(context.len()));
        assert!(build_context(directory.path(), 0).unwrap().is_empty());
    }
}
