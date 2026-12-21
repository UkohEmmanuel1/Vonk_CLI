pub mod openai_compatible;

use anyhow::Result;
use async_trait::async_trait;
use crate::sessions::Message;

#[async_trait]
pub trait ModelProvider: Send + Sync {
    async fn complete(&self, history: &[Message], prompt: &str) -> Result<String>;
}
