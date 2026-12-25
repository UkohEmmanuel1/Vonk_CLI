use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use crate::{config::Settings, sessions::Message};
use super::ModelProvider;

pub struct OpenAiCompatible { client: Client, settings: Settings }

impl OpenAiCompatible {
    pub fn new(settings: Settings) -> Result<Self> {
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(settings.timeout_secs))
            .build().context("build HTTP client")?;
        Ok(Self { client, settings })
    }
}

#[derive(Serialize)]
struct Request<'a> { model: &'a str, messages: Vec<ApiMessage<'a>> }
#[derive(Serialize)]
struct ApiMessage<'a> { role: &'a str, content: &'a str }
#[derive(Deserialize)]
struct Response { choices: Vec<Choice> }
#[derive(Deserialize)]
struct Choice { message: ApiResponseMessage }
#[derive(Deserialize)]
struct ApiResponseMessage { content: Option<String> }

#[async_trait::async_trait]
impl ModelProvider for OpenAiCompatible {
    async fn complete(&self, history: &[Message]) -> Result<String> {
        if history.is_empty() { anyhow::bail!("cannot request a completion with empty message history"); }
        let messages = history.iter()
            .map(|message| ApiMessage { role: &message.role, content: &message.content })
            .collect();
        let url = format!("{}/chat/completions", self.settings.base_url.trim_end_matches('/'));
        let response = self.client.post(url).bearer_auth(&self.settings.api_key)
            .json(&Request { model: &self.settings.model, messages })
            .send().await.context("request to model provider failed")?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            let safe_body: String = body.chars().take(1000).collect();
            anyhow::bail!("model provider returned HTTP {status}: {safe_body}");
        }
        let body: Response = response.json().await.context("provider returned an invalid chat-completion response")?;
        body.choices.into_iter().next().and_then(|choice| choice.message.content)
            .filter(|content| !content.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("provider returned no text completion"))
    }
}
