use std::{path::PathBuf, time::Duration};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use zf_core::{Config, RunOptions, RunStatus};
use zf_kernel::Kernel;

mod services;
#[cfg(windows)]
mod workbench;

const EXAMPLE_CONFIG: &str = r#"[server]
host = "127.0.0.1"
port = 18641
admin_token_env = "ZF_ADMIN_TOKEN"

[storage]
data_dir = "data"

[runtime]
max_turns = 32
max_tool_calls_per_turn = 8
tool_timeout_secs = 60
run_timeout_secs = 900
max_tool_output_chars = 24000
# token_budget = 200000

[policy]
workspace_root = "."
allow_write = false
allow_shell = false
denied_paths = ["private", ".git", "node_modules", "target"]

[[providers]]
id = "openai-main"
kind = "openai"
base_url = "https://api.openai.com/v1"
model = "gpt-4.1-mini"
api_key_env = "OPENAI_API_KEY"
default = true
timeout_secs = 120
# temperature = 0.2
# max_tokens = 4096
"#;

#[derive(Debug, Parser)]
#[command(name = "zf", version, about = "Zhufeng Infinite headless Rust kernel")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Import old Zhufeng history and canvas metadata from its installation folder.
    ImportLegacy {
        #[arg(long)]
        source: PathBuf,
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
    },
    /// Create a starter config.toml.
    Init {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
        #[arg(long)]
        force: bool,
    },
    /// Validate configuration and local prerequisites.
    Doctor {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
    },
    /// Start the authenticated JSON-RPC/HTTP service.
    Serve {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
    },
    /// Open the standalone Windows workbench.
    #[cfg(windows)]
    Workbench {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
        /// Use an existing admin token and connect manually from a browser.
        #[arg(long)]
        no_browser: bool,
    },
    /// Run one task and wait for completion.
    Run {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
        #[arg(short, long)]
        message: String,
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        provider: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long, default_value_t = 120)]
        timeout: u64,
    },
    /// List sessions.
    Sessions {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
    /// Print persisted run events.
    Events {
        #[arg(short, long, default_value = "config.toml")]
        config: PathBuf,
        #[arg(long)]
        run: String,
        #[arg(long, default_value_t = 0)]
        after: i64,
        #[arg(long)]
        follow: bool,
    },
    Services {
        #[command(subcommand)]
        command: services::ServicesCommand,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::ImportLegacy { source, config } => {
            let config_path = config.canonicalize()?;
            let config = Config::load(&config_path)?;
            let directory = config_path
                .parent()
                .context("config has no parent folder")?;
            let storage = zf_storage::Storage::open(
                directory.join(config.storage.data_dir).join("kernel.db"),
            )?;
            let report = storage.import_legacy(&source)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Command::Init { config, force } => init(config, force)?,
        Command::Doctor { config } => doctor(config)?,
        Command::Serve { config } => {
            init_logging();
            let config = Config::load(&config)
                .with_context(|| format!("failed to load {}", config.display()))?;
            let kernel = Kernel::new(config.clone())?;
            print_serve_hint(&config);
            zf_kernel::serve(config, kernel).await?;
        }
        #[cfg(windows)]
        Command::Workbench { config, no_browser } => {
            init_logging();
            workbench::run(config, no_browser).await?;
        }
        Command::Run {
            config,
            message,
            session,
            provider,
            model,
            timeout,
        } => {
            init_logging();
            let config = Config::load(&config)
                .with_context(|| format!("failed to load {}", config.display()))?;
            let kernel = Kernel::new(config)?;
            let session_id = match session {
                Some(id) => id,
                None => {
                    kernel
                        .create_session(
                            short_title(&message),
                            serde_json::json!({"source": "cli"}),
                        )?
                        .id
                }
            };
            let options = RunOptions {
                provider_id: provider,
                model,
                ..RunOptions::default()
            };
            let run = kernel.start_run(&session_id, message, options)?;
            println!("run_id={}", run.id);
            match kernel
                .wait_for_run(&run.id, Duration::from_secs(timeout))
                .await
            {
                Ok(run) => match run.status {
                    RunStatus::Completed => println!("{}", run.output.unwrap_or_default()),
                    status => anyhow::bail!(
                        "run {} ended as {:?}: {}",
                        run.id,
                        status,
                        run.error.unwrap_or_default()
                    ),
                },
                Err(error) => anyhow::bail!(
                    "run {} is still active or waiting for approval: {error}",
                    run.id
                ),
            }
        }
        Command::Sessions { config, limit } => {
            let config = Config::load(&config)
                .with_context(|| format!("failed to load {}", config.display()))?;
            let storage = zf_storage::Storage::open(config.storage.data_dir.join("kernel.db"))?;
            let sessions = storage.list_sessions(limit, 0)?;
            println!("{}", serde_json::to_string_pretty(&sessions)?);
        }
        Command::Events {
            config,
            run,
            after,
            follow,
        } => {
            let config = Config::load(&config)
                .with_context(|| format!("failed to load {}", config.display()))?;
            let storage = zf_storage::Storage::open(config.storage.data_dir.join("kernel.db"))?;
            let mut cursor = after;
            loop {
                let events = storage.list_events(&run, cursor, 500)?;
                for event in events {
                    cursor = cursor.max(event.seq);
                    println!("{}", serde_json::to_string(&event)?);
                }
                let current = storage.get_run(&run)?;
                if !follow || current.status.is_terminal() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        Command::Services { command } => services::run(command).await?,
    }
    Ok(())
}

fn init(path: PathBuf, force: bool) -> Result<()> {
    if path.exists() && !force {
        anyhow::bail!(
            "{} already exists; use --force to replace it",
            path.display()
        );
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, EXAMPLE_CONFIG)?;
    std::fs::create_dir_all("data")?;
    println!("created {}", path.display());
    println!(
        "set OPENAI_API_KEY, then run: zf doctor --config {}",
        path.display()
    );
    Ok(())
}

fn doctor(path: PathBuf) -> Result<()> {
    let config =
        Config::load(&path).with_context(|| format!("failed to load {}", path.display()))?;
    let workspace = std::fs::canonicalize(&config.policy.workspace_root)
        .with_context(|| "workspace_root cannot be canonicalized")?;
    if !workspace.is_dir() {
        anyhow::bail!("workspace_root is not a directory");
    }
    std::fs::create_dir_all(&config.storage.data_dir)?;
    let mut providers = Vec::new();
    for provider in &config.providers {
        let key_status = match provider.api_key_env.as_deref() {
            Some(name) => {
                let present = std::env::var(name).is_ok_and(|value| !value.trim().is_empty());
                serde_json::json!({"env": name, "present": present})
            }
            None => serde_json::json!({"env": null, "present": true}),
        };
        providers.push(serde_json::json!({
            "id": provider.id,
            "kind": provider.kind,
            "model": provider.model,
            "api_key": key_status,
        }));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "config": path,
            "workspace_root": workspace,
            "data_dir": config.storage.data_dir,
            "providers": providers,
            "status": "ok",
        }))?
    );
    Ok(())
}

fn init_logging() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "zf=info,warn".into()),
        )
        .with_target(false)
        .init();
}

fn print_serve_hint(config: &Config) {
    let auth = if std::env::var(
        config
            .server
            .admin_token_env
            .as_deref()
            .unwrap_or("ZF_ADMIN_TOKEN"),
    )
    .is_ok_and(|value| !value.trim().is_empty())
    {
        "enabled"
    } else {
        "required but missing; serve will refuse to start"
    };
    println!(
        "JSON-RPC endpoint: http://{}:{}/rpc",
        config.server.host, config.server.port
    );
    println!("admin token: {auth}");
}

fn short_title(message: &str) -> String {
    message.chars().take(48).collect::<String>()
}
