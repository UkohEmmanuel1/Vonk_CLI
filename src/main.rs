mod config;
mod providers;
mod sessions;
mod workspace;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use colored::Colorize;
use providers::{openai_compatible::OpenAiCompatible, ModelProvider};
use sessions::{Message, SessionStore};
use std::{io::{self, Write}, path::PathBuf};

#[derive(Parser)]
#[command(name="vonk", version, about="A local-first Rust coding agent for your terminal")]
struct Cli { #[command(subcommand)] command: Option<Commands> }
#[derive(Subcommand)]
enum Commands {
    /// Start an interactive session in the current project
    Chat,
    /// Send one prompt to the configured model
    Run { prompt: String },
    /// Inspect the local environment and provider configuration
    Doctor,
    /// Show the detected project root and indexed files
    Workspace { #[arg(default_value=".")] path: PathBuf },
    /// Search text in project files
    Search { query: String, #[arg(short,long,default_value=".")] path: PathBuf },
    /// Build a bounded project context preview
    Context { #[arg(default_value=".")] path: PathBuf },
    /// List saved local sessions
    Sessions,
    /// Resume a saved session by ID
    Resume { id: String },
}
#[tokio::main]
async fn main() -> Result<()> {
    let cli=Cli::parse();
    match cli.command.unwrap_or(Commands::Chat) {
        Commands::Chat => chat().await,
        Commands::Run{prompt} => run_once(&prompt).await,
        Commands::Doctor => doctor(),
        Commands::Workspace{path} => show_workspace(&path),
        Commands::Search{query,path} => { for line in workspace::search(&query,&path,100)? { println!("{line}"); } Ok(()) },
        Commands::Context{path} => { print!("{}",workspace::build_context(&path,20_000)?); Ok(()) },
        Commands::Sessions => { let store=SessionStore::default_store()?; for id in store.list()? { println!("{id}"); } Ok(()) },
        Commands::Resume{id} => resume(&id).await,
    }
}
fn provider() -> Result<OpenAiCompatible> { OpenAiCompatible::new(config::Settings::load()?) }
async fn ask(history:&[Message], prompt:&str) -> Result<String> { provider()?.complete(history,prompt).await }
async fn run_once(prompt:&str) -> Result<()> {
    let mut session=SessionStore::default_store()?.create()?;
    let answer=ask(&[],prompt).await?; println!("{}\n{answer}","Vonk".bold().cyan());
    session.messages.push(Message::user(prompt)); session.messages.push(Message::assistant(answer));
    SessionStore::default_store()?.save(&session)?; Ok(())
}
async fn chat() -> Result<()> {
    let store=SessionStore::default_store()?; let mut session=store.create()?;
    println!("{} {}", "Vonk".bold().cyan(), "— type /exit to leave".dimmed());
    loop {
        print!("{} ",">".green()); io::stdout().flush()?;
        let mut input=String::new(); if io::stdin().read_line(&mut input)?==0 { break; }
        let prompt=input.trim(); if prompt.is_empty(){continue;} if prompt=="/exit" || prompt=="/quit"{break;}
        match ask(&session.messages,prompt).await {
            Ok(answer)=>{ println!("\n{answer}\n"); session.messages.push(Message::user(prompt)); session.messages.push(Message::assistant(answer)); store.save(&session)?; }
            Err(e)=>eprintln!("{} {e:#}","Error:".red()),
        }
    }
    println!("Session saved: {}",session.id); Ok(())
}
async fn resume(id:&str)->Result<()> {
    let store=SessionStore::default_store()?; let mut session=store.load(id)?;
    println!("Resuming session {} ({} messages)",session.id,session.messages.len());
    loop {
        print!("{} ",">".green()); io::stdout().flush()?;
        let mut input=String::new(); if io::stdin().read_line(&mut input)?==0 {break;}
        let prompt=input.trim(); if prompt=="/exit" || prompt=="/quit"{break;} if prompt.is_empty(){continue;}
        match ask(&session.messages,prompt).await { Ok(a)=>{println!("\n{a}\n");session.messages.push(Message::user(prompt));session.messages.push(Message::assistant(a));store.save(&session)?;},Err(e)=>eprintln!("{} {e:#}","Error:".red()) }
    } Ok(())
}
fn doctor()->Result<()> {
    println!("{} {}", "Vonk".bold().cyan(),env!("CARGO_PKG_VERSION"));
    match config::Settings::load() { Ok(s)=>println!("Provider: configured ({})\nModel: {}\nTimeout: {}s",s.base_url,s.model,s.timeout_secs),Err(e)=>println!("Provider: {}",e.to_string().yellow()) }
    let ws=workspace::discover(&std::env::current_dir()?)?;
    println!("Workspace: {}\nIndexed files: {}",ws.root.display(),ws.files.len()); Ok(())
}
fn show_workspace(path:&PathBuf)->Result<()> {
    let ws=workspace::discover(path).with_context(||format!("inspect {}",path.display()))?;
    println!("Root: {}\nFiles indexed: {}",ws.root.display(),ws.files.len());
    for p in ws.files.iter().take(100) { println!("- {}",p.strip_prefix(&ws.root).unwrap_or(p).display()); }
    if ws.files.len()>100 { println!("… and {} more",ws.files.len()-100); } Ok(())
}
