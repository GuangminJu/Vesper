use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Subcommand;
use serde_json::json;
use zf_apps::{Gomoku, Maze, Town};
use zf_automation::{capture_screen, list_windows, Clipboard, Input, Key};
use zf_browser::{BrowserConfig, BrowserProfile, CdpClient};
use zf_jobs::{JobKind, JobStore};
use zf_knowledge::MemoryStore;
use zf_media::{probe_media, resize_image, Downloader};
use zf_plugins::{PluginRegistry, PluginStateStore};
use zf_system::{AuditChain, BackupManager, ReleaseSigner, TrashStore};

#[derive(Debug, Subcommand)]
pub enum ServicesCommand {
    Jobs {
        #[command(subcommand)]
        action: JobsAction,
    },
    Memory {
        #[command(subcommand)]
        action: MemoryAction,
    },
    Plugins {
        #[command(subcommand)]
        action: PluginsAction,
    },
    System {
        #[command(subcommand)]
        action: SystemAction,
    },
    Apps {
        #[command(subcommand)]
        action: AppsAction,
    },
    Automation {
        #[command(subcommand)]
        action: AutomationAction,
    },
    Media {
        #[command(subcommand)]
        action: MediaAction,
    },
    Browser {
        #[command(subcommand)]
        action: BrowserAction,
    },
}

#[derive(Debug, Subcommand)]
pub enum JobsAction {
    List {
        #[arg(long, default_value_t = 50)]
        limit: i64,
        #[arg(long, default_value = "data/jobs.db")]
        db: PathBuf,
    },
    Add {
        name: String,
        #[arg(long, conflicts_with = "cron")]
        interval: Option<u64>,
        #[arg(long, conflicts_with = "interval")]
        cron: Option<String>,
        #[arg(long, default_value = "{}")]
        payload: String,
        #[arg(long, default_value_t = 1)]
        max_attempts: u32,
        #[arg(long, default_value = "data/jobs.db")]
        db: PathBuf,
    },
    Cancel {
        id: String,
        #[arg(long, default_value = "data/jobs.db")]
        db: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum MemoryAction {
    Add {
        content: String,
        #[arg(long, default_value = "")]
        tags: String,
        #[arg(long, default_value = "data/memory.db")]
        db: PathBuf,
    },
    Search {
        query: String,
        #[arg(long, default_value_t = 20)]
        limit: i64,
        #[arg(long, default_value = "data/memory.db")]
        db: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum PluginsAction {
    List {
        #[arg(long, default_value = "plugins")]
        root: PathBuf,
        #[arg(long, default_value = "data/plugins.json")]
        state: PathBuf,
    },
    Enable {
        id: String,
        #[arg(long, default_value = "plugins")]
        root: PathBuf,
        #[arg(long, default_value = "data/plugins.json")]
        state: PathBuf,
    },
    Disable {
        id: String,
        #[arg(long, default_value = "plugins")]
        root: PathBuf,
        #[arg(long, default_value = "data/plugins.json")]
        state: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub enum SystemAction {
    Backup {
        source: PathBuf,
        output: PathBuf,
    },
    Restore {
        archive: PathBuf,
        destination: PathBuf,
    },
    TrashList {
        #[arg(long, default_value = "data/trash")]
        root: PathBuf,
    },
    TrashRestore {
        id: String,
        #[arg(long, default_value = "data/trash")]
        root: PathBuf,
    },
    AuditVerify {
        #[arg(long, default_value = "data/audit.jsonl")]
        path: PathBuf,
    },
    Sign {
        file: PathBuf,
    },
    Verify {
        file: PathBuf,
        public_key: String,
        signature: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum AppsAction {
    Maze {
        #[arg(long, default_value_t = 15)]
        width: usize,
        #[arg(long, default_value_t = 15)]
        height: usize,
    },
    Gomoku,
    TownTick,
}

#[derive(Debug, Subcommand)]
pub enum AutomationAction {
    Windows,
    Screenshot { output: PathBuf },
    ClipboardGet,
    ClipboardSet { text: String },
    Press { key: String },
}

#[derive(Debug, Subcommand)]
pub enum MediaAction {
    Probe {
        file: PathBuf,
    },
    Resize {
        input: PathBuf,
        output: PathBuf,
        width: u32,
        height: u32,
    },
    Download {
        url: String,
        output_dir: PathBuf,
        file_name: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum BrowserAction {
    Eval {
        #[arg(long, default_value = "ws://127.0.0.1:9222/devtools/browser")]
        url: String,
        expression: String,
    },
    Navigate {
        #[arg(long, default_value = "ws://127.0.0.1:9222/devtools/browser")]
        url: String,
        target: String,
    },
    Screenshot {
        #[arg(long, default_value = "ws://127.0.0.1:9222/devtools/browser")]
        url: String,
        output: PathBuf,
    },
    Profile {
        #[arg(long, default_value = "work")]
        name: String,
        #[arg(long, default_value = "data/browser-profiles")]
        root: PathBuf,
    },
}

pub async fn run(command: ServicesCommand) -> Result<()> {
    match command {
        ServicesCommand::Jobs { action } => jobs(action)?,
        ServicesCommand::Memory { action } => memory(action)?,
        ServicesCommand::Plugins { action } => plugins(action)?,
        ServicesCommand::System { action } => system(action)?,
        ServicesCommand::Apps { action } => apps(action)?,
        ServicesCommand::Automation { action } => automation(action)?,
        ServicesCommand::Media { action } => media(action).await?,
        ServicesCommand::Browser { action } => browser(action).await?,
    }
    Ok(())
}

fn jobs(action: JobsAction) -> Result<()> {
    match action {
        JobsAction::List { limit, db } => {
            print_json(&JobStore::open(db)?.list(limit)?)?;
        }
        JobsAction::Add {
            name,
            interval,
            cron,
            payload,
            max_attempts,
            db,
        } => {
            let kind = match (interval, cron) {
                (Some(seconds), _) => JobKind::Interval { seconds },
                (_, Some(expression)) => JobKind::Cron { expression },
                _ => JobKind::Once,
            };
            let payload = serde_json::from_str(&payload).context("invalid job payload JSON")?;
            print_json(&JobStore::open(db)?.add(name, kind, payload, max_attempts)?)?;
        }
        JobsAction::Cancel { id, db } => {
            print_json(&json!({"cancelled": JobStore::open(db)?.cancel(&id)?}))?;
        }
    }
    Ok(())
}

fn memory(action: MemoryAction) -> Result<()> {
    match action {
        MemoryAction::Add { content, tags, db } => {
            let tags = tags
                .split(',')
                .map(str::trim)
                .filter(|tag| !tag.is_empty())
                .map(str::to_string)
                .collect();
            print_json(&MemoryStore::open(db)?.add(content, tags, json!({}))?)?;
        }
        MemoryAction::Search { query, limit, db } => {
            print_json(&MemoryStore::open(db)?.search(&query, limit)?)?;
        }
    }
    Ok(())
}

fn plugins(action: PluginsAction) -> Result<()> {
    match action {
        PluginsAction::List { root, state } => {
            let state = PluginStateStore::load(&state)?;
            let registry = PluginRegistry::scan(&root, &state.enabled)?;
            print_json(&registry.list())?;
        }
        PluginsAction::Enable {
            id,
            root,
            state: state_path,
        } => {
            let mut state = PluginStateStore::load(&state_path)?;
            let mut registry = PluginRegistry::scan(&root, &state.enabled)?;
            registry.enable(&root, &id, &mut state)?;
            state.save(&state_path)?;
            print_json(&registry.get(&id)?)?;
        }
        PluginsAction::Disable {
            id,
            root,
            state: state_path,
        } => {
            let mut state = PluginStateStore::load(&state_path)?;
            let mut registry = PluginRegistry::scan(&root, &state.enabled)?;
            registry.disable(&id, &mut state)?;
            state.save(&state_path)?;
            print_json(&registry.get(&id)?)?;
        }
    }
    Ok(())
}

fn system(action: SystemAction) -> Result<()> {
    match action {
        SystemAction::Backup { source, output } => {
            let bytes = BackupManager::default().create(&source, &output)?;
            print_json(&json!({"output": output, "bytes": bytes}))?;
        }
        SystemAction::Restore {
            archive,
            destination,
        } => {
            BackupManager::default().restore(&archive, &destination)?;
            print_json(&json!({"destination": destination}))?;
        }
        SystemAction::TrashList { root } => print_json(&TrashStore::new(root).list()?)?,
        SystemAction::TrashRestore { id, root } => {
            print_json(&json!({"restored": TrashStore::new(root).restore(&id)?}))?;
        }
        SystemAction::AuditVerify { path } => {
            print_json(&json!({"records": AuditChain::open(path)?.verify()?, "valid": true}))?;
        }
        SystemAction::Sign { file } => {
            let seed = std::env::var("ZF_RELEASE_SEED").context("ZF_RELEASE_SEED must be set")?;
            let signer = ReleaseSigner::from_seed(seed.as_bytes())?;
            print_json(&json!({
                "public_key": signer.verifying_key_hex(),
                "signature": signer.sign_file(&file)?
            }))?;
        }
        SystemAction::Verify {
            file,
            public_key,
            signature,
        } => {
            ReleaseSigner::verify_file(&file, &public_key, &signature)?;
            print_json(&json!({"valid": true}))?;
        }
    }
    Ok(())
}

fn apps(action: AppsAction) -> Result<()> {
    match action {
        AppsAction::Maze { width, height } => {
            let maze = Maze::generate(width, height)?;
            print_json(&json!({
                "width": maze.width,
                "height": maze.height,
                "cells": maze.cells,
                "solution": zf_apps::solve_maze(&maze)
            }))?;
        }
        AppsAction::Gomoku => {
            let game = Gomoku::new(15)?;
            print_json(&json!({
                "size": game.size,
                "turn": format!("{:?}", game.turn),
                "ai_move": game.ai_move()
            }))?;
        }
        AppsAction::TownTick => {
            let mut town = Town::default();
            town.citizens.push(zf_apps::Citizen {
                id: "lin".into(),
                name: "Lin".into(),
                energy: 0.5,
                social: 0.5,
                focus: 0.5,
                role: "engineer".into(),
            });
            town.tick();
            print_json(&json!({"day": town.day, "events": town.events}))?;
        }
    }
    Ok(())
}

fn automation(action: AutomationAction) -> Result<()> {
    match action {
        AutomationAction::Windows => print_json(&list_windows()?)?,
        AutomationAction::Screenshot { output } => {
            capture_screen(output)?;
            print_json(&json!({"saved": true}))?;
        }
        AutomationAction::ClipboardGet => {
            print_json(&json!({"text": Clipboard::new().get_text()?}))?;
        }
        AutomationAction::ClipboardSet { text } => {
            Clipboard::new().set_text(&text)?;
            print_json(&json!({"saved": true}))?;
        }
        AutomationAction::Press { key } => {
            Input::new().press(Key::parse(&key)?)?;
            print_json(&json!({"pressed": key}))?;
        }
    }
    Ok(())
}

async fn media(action: MediaAction) -> Result<()> {
    match action {
        MediaAction::Probe { file } => print_json(&probe_media(file).await?)?,
        MediaAction::Resize {
            input,
            output,
            width,
            height,
        } => {
            resize_image(&input, &output, width, height)?;
            print_json(&json!({"output": output}))?;
        }
        MediaAction::Download {
            url,
            output_dir,
            file_name,
        } => {
            let (path, hash, size) = Downloader::default()
                .download(&url, &output_dir, &file_name)
                .await?;
            print_json(&json!({"path": path, "sha256": hash, "bytes": size}))?;
        }
    }
    Ok(())
}

async fn browser(action: BrowserAction) -> Result<()> {
    match action {
        BrowserAction::Profile { name, root } => {
            let config = BrowserConfig {
                profile_root: root,
                ..BrowserConfig::default()
            };
            let profile = BrowserProfile::create(&config, &name)?;
            print_json(&json!({
                "name": profile.name,
                "user_data_dir": profile.user_data_dir,
                "debugging_url": profile.debugging_url,
                "args": profile.launch_args(&config)
            }))?;
        }
        BrowserAction::Eval { url, expression } => {
            let client = CdpClient::connect(&url).await?;
            print_json(&client.evaluate(&expression).await?)?;
        }
        BrowserAction::Navigate { url, target } => {
            let client = CdpClient::connect(&url).await?;
            print_json(&client.navigate(&target).await?)?;
        }
        BrowserAction::Screenshot { url, output } => {
            let client = CdpClient::connect(&url).await?;
            std::fs::write(output, client.screenshot(true).await?)?;
            print_json(&json!({"saved": true}))?;
        }
    }
    Ok(())
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
