use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{fs, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message { pub role: String, pub content: String }
impl Message {
    pub fn user(content: impl Into<String>) -> Self { Self { role: "user".into(), content: content.into() } }
    pub fn assistant(content: impl Into<String>) -> Self { Self { role: "assistant".into(), content: content.into() } }
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Session { pub id: String, pub created_at: u64, pub messages: Vec<Message> }
pub struct SessionStore { root: PathBuf }
impl SessionStore {
    pub fn new(root: PathBuf) -> Self { Self { root } }
    pub fn default_store() -> Result<Self> { Ok(Self::new(crate::config::Settings::data_dir()?.join("sessions"))) }
    pub fn create(&self) -> Result<Session> {
        fs::create_dir_all(&self.root).context("create session directory")?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
        Ok(Session { id: format!("{}-{}", now, std::process::id()), created_at: now as u64, messages: Vec::new() })
    }
    pub fn save(&self, session: &Session) -> Result<PathBuf> {
        fs::create_dir_all(&self.root).context("create session directory")?;
        let target = self.root.join(format!("{}.json", session.id));
        let temp = self.root.join(format!(".{}.tmp", session.id));
        let bytes = serde_json::to_vec_pretty(session)?;
        fs::write(&temp, bytes).context("write session temporary file")?;
        if let Err(e) = fs::rename(&temp, &target) { let _ = fs::remove_file(&temp); return Err(e).context("commit session file"); }
        Ok(target)
    }
    pub fn load(&self, id: &str) -> Result<Session> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') { anyhow::bail!("invalid session id"); }
        let path = self.root.join(format!("{id}.json"));
        let data = fs::read(&path).with_context(|| format!("read session {}", path.display()))?;
        Ok(serde_json::from_slice(&data).context("parse session file")?)
    }
    pub fn list(&self) -> Result<Vec<String>> {
        if !self.root.exists() { return Ok(Vec::new()); }
        let mut ids = fs::read_dir(&self.root)?.filter_map(|e| e.ok()).filter_map(|e| {
            let p=e.path(); if p.extension().and_then(|s|s.to_str())=="json" { p.file_stem().and_then(|s|s.to_str()).map(str::to_owned) } else { None }
        }).collect::<Vec<_>>();
        ids.sort(); ids.reverse(); Ok(ids)
    }
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test] fn session_round_trip_and_rejects_traversal() {
  let dir=tempfile::tempdir().unwrap(); let store=SessionStore::new(dir.path().to_path_buf());
  let mut s=store.create().unwrap(); s.messages.push(Message::user("hello")); store.save(&s).unwrap();
  assert_eq!(store.load(&s.id).unwrap().messages[0].content,"hello");
  assert!(store.load("../secrets").is_err());
 }
}
