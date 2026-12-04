use std::process::Command;

use zf_core::{Error, Result};

use crate::ensure_supported;

pub fn launch(program: &str, args: &[String]) -> Result<u32> {
    if program.trim().is_empty() {
        return Err(Error::InvalidRequest("program cannot be empty".into()));
    }
    let child = Command::new(program)
        .args(args)
        .spawn()
        .map_err(|error| Error::Tool(format!("failed to launch {program}: {error}")))?;
    Ok(child.id())
}

pub fn terminate(pid: u32) -> Result<()> {
    ensure_supported()?;
    #[cfg(windows)]
    {
        let output = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .output()
            .map_err(|error| Error::Tool(format!("taskkill failed: {error}")))?;
        if !output.status.success() {
            return Err(Error::Tool(format!(
                "taskkill exited with {}",
                output.status
            )));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        ensure_supported()
    }
}
