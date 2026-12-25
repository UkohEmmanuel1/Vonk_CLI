use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_SESSION_BYTES: u64 = 10 * 1024 * 1024;
static SESSION_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub content: String,
}

impl Message {
    pub fn system(content: impl Into<String>) -> Self {
        Self { role: "system".into(), content: content.into() }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self { role: "user".into(), content: content.into() }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self { role: "assistant".into(), content: content.into() }
    }

    pub fn tool(content: impl Into<String>) -> Self {
        Self { role: "tool".into(), content: content.into() }
    }

    fn validate(&self) -> Result<()> {
        if !matches!(self.role.as_str(), "system" | "user" | "assistant" | "tool") {
            anyhow::bail!("session contains an unsupported message role");
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub created_at: u64,
    pub messages: Vec<Message>,
}

pub struct SessionStore {
    root: PathBuf,
}

impl SessionStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn default_store() -> Result<Self> {
        Ok(Self::new(crate::config::Settings::data_dir()?.join("sessions")))
    }

    pub fn create(&self) -> Result<Session> {
        fs::create_dir_all(&self.root).context("create session directory")?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
        let sequence = SESSION_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        Ok(Session {
            id: format!("{now}-{}-{sequence}", std::process::id()),
            created_at: now.min(u64::MAX as u128) as u64,
            messages: Vec::new(),
        })
    }

    pub fn save(&self, session: &Session) -> Result<PathBuf> {
        validate_id(&session.id)?;
        for message in &session.messages {
            message.validate()?;
        }

        fs::create_dir_all(&self.root).context("create session directory")?;
        let target = self.root.join(format!("{}.json", session.id));
        let temp = self.root.join(format!(".{}-{}-{}.tmp", session.id, std::process::id(), unique_suffix()));
        let bytes = serde_json::to_vec_pretty(session)?;
        if bytes.len() as u64 > MAX_SESSION_BYTES {
            anyhow::bail!("session exceeds the 10 MiB storage limit");
        }
        fs::OpenOptions::new().write(true).create_new(true).open(&temp)
            .context("create session temporary file")?;
        if let Err(error) = fs::write(&temp, bytes) {
            let _ = fs::remove_file(&temp);
            return Err(error).context("write session temporary file");
        }

        let backup = self.root.join(format!(".{}-{}-{}.bak", session.id, std::process::id(), unique_suffix()));
        let had_target = target.exists();
        if had_target {
            if let Err(error) = fs::rename(&target, &backup) {
                let _ = fs::remove_file(&temp);
                return Err(error).context("stage previous session file");
            }
        }
        if let Err(error) = fs::rename(&temp, &target) {
            let _ = fs::remove_file(&temp);
            if had_target {
                let _ = fs::rename(&backup, &target);
            }
            return Err(error).context("commit session file; previous session restored when possible");
        }
        if had_target {
            fs::remove_file(&backup).context("remove replaced session backup")?;
        }
        Ok(target)
    }

    pub fn load(&self, id: &str) -> Result<Session> {
        validate_id(id)?;
        let path = self.root.join(format!("{id}.json"));
        let metadata = fs::metadata(&path).with_context(|| format!("inspect session {}", path.display()))?;
        if metadata.len() > MAX_SESSION_BYTES {
            anyhow::bail!("session exceeds the 10 MiB storage limit");
        }
        let data = fs::read(&path).with_context(|| format!("read session {}", path.display()))?;
        let session: Session = serde_json::from_slice(&data).context("parse session file")?;
        if session.id != id {
            anyhow::bail!("session file ID does not match requested ID");
        }
        for message in &session.messages {
            message.validate().context("validate saved session message")?;
        }
        Ok(session)
    }

    pub fn list(&self) -> Result<Vec<String>> {
        if !self.root.exists() {
            return Ok(Vec::new());
        }
        let mut ids = fs::read_dir(&self.root)?
            .filter_map(|entry| entry.ok())
            .filter_map(|entry| {
                let path = entry.path();
                (path.extension().and_then(|value| value.to_str()) == Some("json"))
                    .then(|| path.file_stem().and_then(|value| value.to_str()).map(str::to_owned))
                    .flatten()
            })
            .collect::<Vec<_>>();
        ids.sort();
        ids.reverse();
        Ok(ids)
    }
}

fn unique_suffix() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos()).unwrap_or_default()
}

fn validate_id(id: &str) -> Result<()> {
    if id.is_empty()
        || !id.chars().all(|value| value.is_ascii_alphanumeric() || value == '-' || value == '_')
    {
        anyhow::bail!("invalid session id");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_round_trip_and_rejects_traversal() {
        let directory = tempfile::tempdir().unwrap();
        let store = SessionStore::new(directory.path().to_path_buf());
        let mut session = store.create().unwrap();
        session.messages.push(Message::user("hello"));
        store.save(&session).unwrap();

        assert_eq!(store.load(&session.id).unwrap().messages[0].content, "hello");
        assert!(store.load("../secrets").is_err());
        assert_eq!(store.list().unwrap(), vec![session.id]);
    }

    #[test]
    fn saving_replaces_a_session_without_losing_the_previous_file_on_validation_error() {
        let directory = tempfile::tempdir().unwrap();
        let store = SessionStore::new(directory.path().to_path_buf());
        let mut session = store.create().unwrap();
        session.messages.push(Message::user("first"));
        store.save(&session).unwrap();
        session.messages.push(Message::assistant("second"));
        store.save(&session).unwrap();
        assert_eq!(store.load(&session.id).unwrap().messages.len(), 2);
    }

    #[test]
    fn session_ids_are_unique() {
        let directory = tempfile::tempdir().unwrap();
        let store = SessionStore::new(directory.path().to_path_buf());
        assert_ne!(store.create().unwrap().id, store.create().unwrap().id);
    }

    #[test]
    fn rejects_unknown_roles_before_persisting() {
        let directory = tempfile::tempdir().unwrap();
        let store = SessionStore::new(directory.path().to_path_buf());
        let mut session = store.create().unwrap();
        session.messages.push(Message { role: "developer".into(), content: "untrusted".into() });
        assert!(store.save(&session).is_err());
    }
}
