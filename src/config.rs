use anyhow::{Context, Result};
use std::{env, path::PathBuf};

#[derive(Clone, Debug)]
pub struct Settings {
    pub api_key: String,
    pub base_url: String,
    pub model: String,
    pub timeout_secs: u64,
}

impl Settings {
    pub fn load() -> Result<Self> {
        let api_key = env::var("VONK_API_KEY").context("VONK_API_KEY is not set")?;
        if api_key.trim().is_empty() {
            anyhow::bail!("VONK_API_KEY is empty");
        }

        let base_url = env::var("VONK_BASE_URL")
            .unwrap_or_else(|_| "https://api.openai.com/v1".into());
        let model = env::var("VONK_MODEL").unwrap_or_else(|_| "gpt-4o-mini".into());
        if model.trim().is_empty() {
            anyhow::bail!("VONK_MODEL is empty");
        }

        let timeout_secs = match env::var("VONK_TIMEOUT_SECS") {
            Ok(value) => value
                .parse::<u64>()
                .context("VONK_TIMEOUT_SECS must be a positive integer")?,
            Err(_) => 90,
        };
        if timeout_secs == 0 {
            anyhow::bail!("VONK_TIMEOUT_SECS must be greater than zero");
        }

        let parsed = reqwest::Url::parse(&base_url).context("VONK_BASE_URL must be a valid URL")?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            anyhow::bail!("VONK_BASE_URL must be an absolute HTTP or HTTPS URL");
        }

        Ok(Self {
            api_key,
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
            timeout_secs,
        })
    }

    pub fn data_dir() -> Result<PathBuf> {
        let root = dirs::data_local_dir().context("cannot determine local data directory")?;
        Ok(root.join("vonk"))
    }
}
