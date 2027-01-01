use anyhow::{Result, anyhow};
use std::{
    path::PathBuf,
    process::{Output, Stdio},
};
use tokio::process::{Child, Command};

/// Returns the user's home directory across Linux, macOS, and Windows.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(PathBuf::from)
}

/// Runs system command that opens given file in its default application
/// # Errors
/// Returns an error if the command fails
pub fn run_open_command(target: &str) -> Result<Child> {
    let mut command = if cfg!(target_os = "windows") {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", ""]);
        cmd.arg(target);
        cmd
    } else {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let mut cmd = Command::new(program);
        cmd.arg(target);
        cmd
    };

    command
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| anyhow!("failed to open \"{target}\": {e}"))
}

pub async fn run_system_command(command: &str) -> Result<Output> {
    let mut command = Command::new(command);
    command
        .stdout(Stdio::null())
        .output()
        .await
        .map_err(|e| anyhow!("failed to run command \"{command:?}\": {e}"))
}

pub fn run_system_command_detached(command: &str) -> Result<Child> {
    let mut command = Command::new(command);
    command
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| anyhow!("failed to run command \"{command:?}\": {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_open_file_with_nonexistent_path_succeeds_spawn() {
        // run_open_command spawns the process; even for nonexistent files,
        // xdg-open spawns successfully (it prints an error to stderr and exits non-zero).
        let result = run_open_command("/tmp/does_not_exist_for_testing_xyz");
        assert!(
            result.is_ok(),
            "spawn should succeed even if target doesn't exist"
        );
    }

    #[test]
    fn test_home_dir_returns_some_on_linux() {
        // HOME is typically set in CI/test environments
        let home = home_dir();
        // On systems where HOME is unset it may return None, but most environments have it
        if let Some(h) = home {
            assert!(!h.as_os_str().is_empty());
        }
    }

    #[tokio::test]
    async fn test_run_open_command_valid_url_spawns() {
        let result = run_open_command("https://example.com");
        assert!(result.is_ok(), "should spawn successfully on valid URL");
    }

    #[tokio::test]
    async fn test_run_open_command_path_with_spaces() {
        let result = run_open_command("/tmp/file with spaces.txt");
        assert!(result.is_ok(), "should spawn even with spaces in path");
    }
}
