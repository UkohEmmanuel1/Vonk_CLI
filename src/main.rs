mod agent;
mod config;
mod providers;
mod sessions;
mod tools;
mod workspace;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use colored::Colorize;
use providers::{openai_compatible::OpenAiCompatible, ModelProvider};
use sessions::{Session, SessionStore};
use std::{io::{self, Write}, path::{Path, PathBuf}};

const CONTEXT_BUDGET: usize = 12_000;

#[derive(Parser)]
#[command(name = "vonk", version, about = "A local-first Rust coding agent for your terminal")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start an interactive agent session in the current project
    Chat,
    /// Give the agent one task, allowing approved tool operations
    Run { prompt: String },
    /// Inspect local environment and provider configuration
    Doctor,
    /// Show detected project root and indexed files
    Workspace { #[arg(default_value = ".")] path: PathBuf },
    /// Search text in project files
    Search { query: String, #[arg(short, long, default_value = ".")] path: PathBuf },
    /// Build a bounded project-context preview
    Context { #[arg(default_value = ".")] path: PathBuf },
    /// List saved local sessions
    Sessions,
    /// Resume a saved agent session by ID
    Resume { id: String },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command.unwrap_or(Commands::Chat) {
        Commands::Chat => chat().await,
        Commands::Run { prompt } => run_once(&prompt).await,
        Commands::Doctor => doctor(),
        Commands::Workspace { path } => show_workspace(&path),
        Commands::Search { query, path } => {
            for line in workspace::search(&query, &path, 100)? { println!("{line}"); }
            Ok(())
        }
        Commands::Context { path } => {
            print!("{}", workspace::build_context(&path, CONTEXT_BUDGET)?);
            Ok(())
        }
        Commands::Sessions => {
            for id in SessionStore::default_store()?.list()? { println!("{id}"); }
            Ok(())
        }
        Commands::Resume { id } => resume(&id).await,
    }
}

fn provider() -> Result<OpenAiCompatible> {
    OpenAiCompatible::new(config::Settings::load()?)
}

fn workspace_context() -> Result<(PathBuf, String)> {
    let current = std::env::current_dir()?;
    let workspace = workspace::discover(&current)?;
    let context = workspace::build_context(&workspace.root, CONTEXT_BUDGET)?;
    Ok((workspace.root, context))
}

async fn run_once(prompt: &str) -> Result<()> {
    let store = SessionStore::default_store()?;
    let mut session = store.create()?;
    let model = provider()?;
    let (root, context) = workspace_context()?;
    let answer = agent::run_turn(&model, &mut session, prompt, &context, &root).await?;
    println!("{}\n{answer}", "Vonk".bold().cyan());
    store.save(&session)?;
    println!("\nSession: {}", session.id.dimmed());
    Ok(())
}

async fn chat_loop(mut session: Session, store: SessionStore) -> Result<()> {
    let model = provider()?;
    println!("{} {}", "Vonk".bold().cyan(), "— type /exit to leave".dimmed());
    loop {
        print!("{} ", ">".green());
        io::stdout().flush()?;
        let mut input = String::new();
        if io::stdin().read_line(&mut input)? == 0 { break; }
        let prompt = input.trim();
        if prompt.is_empty() { continue; }
        if prompt == "/exit" || prompt == "/quit" { break; }

        let result = (|| -> Result<(PathBuf, String)> { workspace_context() })();
        let (root, context) = match result {
            Ok(value) => value,
            Err(error) => {
                eprintln!("{} {error:#}", "Workspace error:".red());
                continue;
            }
        };

        match agent::run_turn(&model, &mut session, prompt, &context, &root).await {
            Ok(answer) => {
                println!("\n{answer}\n");
                store.save(&session)?;
            }
            Err(error) => eprintln!("{} {error:#}", "Error:".red()),
        }
    }
    println!("Session saved: {}", session.id);
    Ok(())
}

async fn chat() -> Result<()> {
    let store = SessionStore::default_store()?;
    let session = store.create()?;
    chat_loop(session, store).await
}

async fn resume(id: &str) -> Result<()> {
    let store = SessionStore::default_store()?;
    let session = store.load(id)?;
    println!("Resuming session {} ({} messages)", session.id, session.messages.len());
    chat_loop(session, store).await
}

fn doctor() -> Result<()> {
    println!("{} {}", "Vonk".bold().cyan(), env!("CARGO_PKG_VERSION"));
    match config::Settings::load() {
        Ok(settings) => println!(
            "Provider configuration: valid ({})\nModel: {}\nTimeout: {}s (connection not tested)",
            settings.base_url, settings.model, settings.timeout_secs
        ),
        Err(error) => println!("Provider configuration: {}", error.to_string().yellow()),
    }
    let current = std::env::current_dir()?;
    let workspace = workspace::discover(&current)?;
    println!("Workspace: {}\nIndexed files: {}", workspace.root.display(), workspace.files.len());
    println!("Session storage: {}", config::Settings::data_dir()?.join("sessions").display());
    Ok(())
}

fn show_workspace(path: &Path) -> Result<()> {
    let workspace = workspace::discover(path)
        .with_context(|| format!("inspect {}", path.display()))?;
    println!("Root: {}\nFiles indexed: {}", workspace.root.display(), workspace.files.len());
    for path in workspace.files.iter().take(100) {
        println!("- {}", path.strip_prefix(&workspace.root).unwrap_or(path).display());
    }
    if workspace.files.len() > 100 {
        println!("… and {} more", workspace.files.len() - 100);
    }
    Ok(())
}
