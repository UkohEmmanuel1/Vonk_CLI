use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use crate::{config::Settings, sessions::Message};
use super::ModelProvider;

pub struct OpenAiCompatible { client: Client, settings: Settings }
impl OpenAiCompatible {
    pub fn new(settings: Settings) -> Result<Self> {
        let client = Client::builder().timeout(std::time::Duration::from_secs(settings.timeout_secs)).build().context("build HTTP client")?;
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
struct ApiResponseMessage { content: String }

#[async_trait::async_trait]
impl ModelProvider for OpenAiCompatible {
    async fn complete(&self, history: &[Message], prompt: &str) -> Result<String> {
        let mut messages: Vec<ApiMessage<'_>> = history.iter().map(|m| ApiMessage { role: &m.role, content: &m.content }).collect();
        messages.push(ApiMessage { role: "user", content: prompt });
        let url = format!("{}/chat/completions", self.settings.base_url);
        let response = self.client.post(url).bearer_auth(&self.settings.api_key)
            .json(&Request { model: &self.settings.model, messages }).send().await.context("request to model provider failed")?;
        let status = response.status();
        if !status.is_success() { anyhow::bail!("model provider returned HTTP {status}; check provider settings and credentials"); }
        let body: Response = response.json().await.context("provider returned an invalid chat-completion response")?;
        body.choices.into_iter().next().map(|c| c.message.content)
            .ok_or_else(|| anyhow::anyhow!("provider returned no completion choices"))
    }
}
