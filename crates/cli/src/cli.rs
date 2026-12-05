use clap::{Parser, Subcommand, ValueHint::FilePath};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "Web Assistant", version, about = "If no command is provided, the TUI will be launched", long_about = None)]
pub struct Cli {
    /// Relative or absolute path to config file
    #[arg(short, long, value_name = "json file", default_value = config::DEFAULT_CONFIG_FILE, value_hint=FilePath)]
    pub config_path: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Runs a workflow
    Run {
        /// Workflow name or path to workflow file
        #[arg(short, long, required = true, value_name = "name or json file")]
        workflow: String,
    },

    /// Initializes default config.json
    InitConfig {
        /// Custom path to where config file will be created
        #[arg(short, long, default_value = config::DEFAULT_CONFIG_FILE, value_hint=FilePath)]
        output_path: Option<PathBuf>,
    },

    /// Explains the config file
    ExplainConfig {},

    /// Explain workflow file structure
    ExplainWorkflow {
        #[arg(short, long)]
        include_example: Option<bool>,
    },
}

#[must_use]
pub fn get_cli() -> Cli {
    Cli::parse()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_default_config_path() -> anyhow::Result<()> {
        let cli = Cli::try_parse_from(["test"])?;
        assert_eq!(
            cli.config_path.as_deref(),
            Some(PathBuf::from(config::DEFAULT_CONFIG_FILE).as_path())
        );
        Ok(())
    }

    #[test]
    fn test_cli_custom_config_path() -> anyhow::Result<()> {
        let cli = Cli::try_parse_from(["test", "--config-path", "/custom/config.json"])?;
        assert_eq!(
            cli.config_path.as_deref(),
            Some(PathBuf::from("/custom/config.json").as_path())
        );
        Ok(())
    }

    #[test]
    fn test_cli_short_option() -> anyhow::Result<()> {
        let cli = Cli::try_parse_from(["test", "-c", "./my-config.json"])?;
        assert_eq!(
            cli.config_path.as_deref(),
            Some(PathBuf::from("./my-config.json").as_path())
        );
        Ok(())
    }

    #[test]
    fn test_cli_init_config_command() -> anyhow::Result<()> {
        let cli =
            Cli::try_parse_from(["test", "init-config", "--output-path", "/tmp/config.json"])?;
        match cli.command {
            Some(Commands::InitConfig { output_path }) => {
                assert_eq!(
                    output_path.as_deref(),
                    Some(PathBuf::from("/tmp/config.json").as_path())
                );
            }
            _ => {
                return Err(anyhow::anyhow!("Expected InitConfig command"));
            }
        }
        Ok(())
    }

    #[test]
    fn test_cli_no_command() -> anyhow::Result<()> {
        let cli = Cli::try_parse_from(["test"])?;
        assert!(cli.command.is_none());
        Ok(())
    }

    #[test]
    fn test_cli_run_command() -> anyhow::Result<()> {
        let cli = Cli::try_parse_from(["test", "run", "--workflow", "my-workflow"])?;
        match cli.command {
            Some(Commands::Run { workflow }) => assert_eq!(workflow, "my-workflow"),
            _ => {
                return Err(anyhow::anyhow!("Expected Run command"));
            }
        }
        Ok(())
    }

    #[test]
    fn test_cli_run_command_short() -> anyhow::Result<()> {
        let cli = Cli::try_parse_from(["test", "run", "-w", "short-wf"])?;
        match cli.command {
            Some(Commands::Run { workflow }) => assert_eq!(workflow, "short-wf"),
            _ => {
                return Err(anyhow::anyhow!("Expected Run command"));
            }
        }
        Ok(())
    }

    #[test]
    fn test_cli_explain_config_command() -> anyhow::Result<()> {
        let cli = Cli::try_parse_from(["test", "explain-config"])?;
        assert!(matches!(cli.command, Some(Commands::ExplainConfig {})));
        Ok(())
    }

    #[test]
    fn test_cli_init_config_default_path() -> anyhow::Result<()> {
        let cli = Cli::try_parse_from(["test", "init-config"])?;
        match cli.command {
            Some(Commands::InitConfig { output_path }) => {
                assert_eq!(
                    output_path.as_deref(),
                    Some(PathBuf::from(config::DEFAULT_CONFIG_FILE).as_path())
                );
            }
            _ => {
                return Err(anyhow::anyhow!("Expected InitConfig command"));
            }
        }
        Ok(())
    }
}
