use std::{
    io::{self, IsTerminal, Write},
    net::IpAddr,
    path::PathBuf,
    process::Command,
};

use anyhow::{ensure, Context, Result};
use windows::Win32::System::Console::{
    GetConsoleMode, GetStdHandle, SetConsoleMode, CONSOLE_MODE, ENABLE_ECHO_INPUT, STD_INPUT_HANDLE,
};
use zf_core::Config;
use zf_kernel::Kernel;

pub(crate) async fn run(path: PathBuf, no_browser: bool) -> Result<()> {
    if !no_browser {
        let executable = std::env::current_exe()?.with_file_name("zf-desktop.exe");
        ensure!(
            executable.is_file(),
            "build the desktop workbench with cargo build --locked -p zf-desktop"
        );
        let mut launch = Command::new(executable);
        if path.exists() || path != std::path::Path::new("config.toml") {
            launch.arg("--config").arg(path.canonicalize()?);
        }
        launch.spawn().context("could not launch zf-desktop.exe")?;
        return Ok(());
    }
    if !path.exists() && path == std::path::Path::new("config.toml") {
        super::init(path.clone(), false)?;
    }
    let config =
        Config::load(&path).with_context(|| format!("failed to load {}", path.display()))?;
    let host = config.server.host.trim_matches(['[', ']']);
    ensure!(
        host == "localhost"
            || host
                .parse::<IpAddr>()
                .is_ok_and(|address| address.is_loopback()),
        "the workbench requires a loopback server.host, such as 127.0.0.1"
    );
    let admin_env = config
        .server
        .admin_token_env
        .as_deref()
        .context("set server.admin_token_env in config.toml")?;
    ensure!(
        nonempty_env(admin_env).is_some(),
        "set {admin_env} when using --no-browser"
    );

    for name in config
        .providers
        .iter()
        .filter_map(|provider| provider.api_key_env.as_deref())
        .filter(|name| !name.trim().is_empty())
    {
        if nonempty_env(name).is_none() {
            std::env::set_var(name, read_key(name)?);
        }
    }

    let kernel = Kernel::new(config.clone())?;
    zf_kernel::serve_with_ready(config, kernel, |address| {
        println!("工作台 http://{address}/（Ctrl+C 停止服务）");
    })
    .await?;
    Ok(())
}

fn nonempty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn read_key(name: &str) -> Result<String> {
    let input = io::stdin();
    ensure!(
        input.is_terminal(),
        "set the model API key environment variable {name} before starting the workbench"
    );
    print!("请输入模型 API 密钥（{name}，输入不会回显） ");
    io::stdout().flush()?;

    // Keep the console's original mode and restore it even if reading fails.
    let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE)? };
    let mut mode = CONSOLE_MODE(0);
    unsafe {
        GetConsoleMode(handle, &mut mode)?;
        SetConsoleMode(handle, CONSOLE_MODE(mode.0 & !ENABLE_ECHO_INPUT.0))?;
    }
    let mut line = String::new();
    let result = input.read_line(&mut line);
    unsafe { SetConsoleMode(handle, mode)? };
    println!();
    result?;
    let key = line.trim();
    ensure!(
        !key.is_empty(),
        "set {name} or configure a local model provider"
    );
    Ok(key.to_owned())
}
