use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};
use colored::Colorize;
use serde::{Deserialize, Serialize};
use std::{env, io::{self, Write}, path::PathBuf};

#[derive(Parser)]
#[command(name = "vonk", version, about = "An open, Rust-powered agentic coding environment")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start an interactive AI session in the current project
    Chat,
    /// Send a single prompt to the configured model
    Run { prompt: String },
    /// Check the local Vonk CLI environment
    Doctor,
    /// Print the detected workspace
    Workspace,
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<Message<'a>>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Message<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: ResponseMessage,
}

#[derive(Deserialize)]
struct ResponseMessage {
    content: String,
}

fn workspace() -> Result<PathBuf> {
    let path = env::current_dir().context("cannot determine current directory")?;
    Ok(path)
}

fn config() -> Result<(String, String, String)> {
    let key = env::var("VONK_API_KEY").map_err(|_| anyhow!("VONK_API_KEY is not set"))?;
    let base = env::var("VONK_BASE_URL")
        .unwrap_or_else(|_| "https://api.openai.com/v1".to_string());
    let model = env::var("VONK_MODEL").unwrap_or_else(|_| "gpt-4o-mini".to_string());
    Ok((key, base.trim_end_matches('/').to_string(), model))
}

async fn ask(prompt: &str) -> Result<String> {
    let (key, base, model) = config()?;
    let client = reqwest::Client::new();
    let body = ChatRequest {
        model: &model,
        messages: vec![Message { role: "user", content: prompt }],
    };
    let response = client
        .post(format!("{base}/chat/completions"))
        .bearer_auth(key)
        .json(&body)
        .send()
        .await
        .context("failed to contact model provider")?;

    let status = response.status();
    if !status.is_success() {
        let detail = response.text().await.unwrap_or_default();
        return Err(anyhow!("provider returned {status}: {detail}"));
    }

    let data: ChatResponse = response.json().await.context("invalid chat completion response")?;
    data.choices.into_iter().next()
        .map(|choice| choice.message.content)
        .ok_or_else(|| anyhow!("provider returned no response choices"))
}

fn print_workspace() -> Result<()> {
    let path = workspace()?;
    println!("{} {}", "Workspace:".bold(), path.display());
    println!("{} {}", "Git repository:".bold(), if path.join(".git").exists() { "yes" } else { "not detected here" });
    Ok(())
}

fn doctor() -> Result<()> {
    println!("{} {}", "Vonk CLI".bold().green(), env!("CARGO_PKG_VERSION"));
    println!("{} {}", "Rust executable:".bold(), "running");
    match config() {
        Ok((_, base, model)) => {
            println!("{} configured", "Provider:".bold());
            println!("{} {base}", "Base URL:".bold());
            println!("{} {model}", "Model:".bold());
        }
        Err(_) => println!("{} not configured (set VONK_API_KEY)", "Provider:".bold().yellow()),
    }
    print_workspace()
}

async fn chat() -> Result<()> {
    println!("{} {}", "Vonk".bold().green(), "— terminal coding assistant".dimmed());
    println!("Type /exit to quit. Provider: set VONK_API_KEY, VONK_BASE_URL and VONK_MODEL.");
    loop {
        print!("{} ", "you>".cyan().bold());
        io::stdout().flush()?;
        let mut input = String::new();
        if io::stdin().read_line(&mut input)? == 0 { break; }
        let prompt = input.trim();
        if prompt.is_empty() { continue; }
        if prompt == "/exit" || prompt == "/quit" { break; }
        match ask(prompt).await {
            Ok(answer) => println!("{}\n{}", "vonk>".green().bold(), answer),
            Err(error) => eprintln!("{} {error:#}", "error:".red().bold()),
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Commands::Chat) | None => chat().await?,
        Some(Commands::Run { prompt }) => println!("{}", ask(&prompt).await?),
        Some(Commands::Doctor) => doctor()?,
        Some(Commands::Workspace) => print_workspace()?,
    }
    Ok(())
}
