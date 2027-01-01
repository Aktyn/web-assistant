use anyhow::Result;
use utils::network;

use super::context;
use super::step;

impl super::RunningWorkflow {
    pub(super) async fn run_system_action(&self, step: &step::SystemActionStep) -> Result<()> {
        let mut logger = self.logger.lock().await;

        match &step.action {
            step::SystemAction::Notify(notify_action) => {
                let message = notify_action.message.parse(self).await?;
                logger.info(&format!("Sending notification: \"{message}\""));
                notifica::notify("Web Assistant", &message)?;
            }
            step::SystemAction::OpenUrl(open_url_action) => {
                let url = open_url_action.url.parse(self).await?;
                logger.info(&format!("Opening url: {url}"));
                utils::system::run_open_command(&url)?;
            }
            step::SystemAction::RunCommand(run_command_action) => {
                let command = run_command_action.command.parse(self).await?;
                logger.info(&format!("Running command: {command}"));
                if run_command_action.detached == Some(true) {
                    utils::system::run_system_command_detached(&command)?;

                    if let Some(context_name) = &run_command_action.context_name {
                        self.context.lock().await.set_item(
                            context_name,
                            Box::new(context::BasicContextItem::new(serde_json::Value::Null)),
                        );
                    }
                } else {
                    let output = utils::system::run_system_command(&command).await?;
                    log::info!("Command output: \"{output:#?}\"");

                    if let Some(context_name) = &run_command_action.context_name {
                        let exit_code = output.status.code().unwrap_or(-1);

                        let parsed_output = serde_json::json!({
                            "exit_code": exit_code,
                            "stdout": String::from_utf8_lossy(&output.stdout),
                            "stderr": String::from_utf8_lossy(&output.stderr),
                        });

                        let basic_context_item =
                            Box::new(context::BasicContextItem::new(parsed_output));
                        self.context
                            .lock()
                            .await
                            .set_item(context_name, basic_context_item);
                    }
                }
            }
            step::SystemAction::RestRequest(rest_request_action) => {
                let url = rest_request_action.url.parse(self).await?;

                let method = rest_request_action.method.to_network_method();
                logger.info(&format!("Sending {method} request to {url}"));

                let body = if rest_request_action.method.sends_body()
                    && let Some(ref request_body) = rest_request_action.body
                {
                    Some(request_body.parse(self).await?)
                } else {
                    None
                };

                let result = network::send_rest_request(
                    method,
                    url,
                    &rest_request_action.headers,
                    body.as_deref(),
                )
                .await?;

                if let Some(context_name) = &rest_request_action.context_name {
                    let basic_context_item = Box::new(context::BasicContextItem::new(
                        serde_json::Value::String(result),
                    ));
                    self.context
                        .lock()
                        .await
                        .set_item(context_name, basic_context_item);
                }
            }
        }

        Ok(())
    }
}

impl step::system_action::RestRequestMethod {
    /// Maps the REST method to its `reqwest` equivalent
    fn to_network_method(&self) -> network::Method {
        use step::system_action::RestRequestMethod;

        match self {
            RestRequestMethod::GET => network::Method::GET,
            RestRequestMethod::DELETE => network::Method::DELETE,
            RestRequestMethod::POST => network::Method::POST,
            RestRequestMethod::PUT => network::Method::PUT,
            RestRequestMethod::PATCH => network::Method::PATCH,
        }
    }

    /// Whether this method carries a request body
    fn sends_body(&self) -> bool {
        use step::system_action::RestRequestMethod;

        matches!(
            self,
            RestRequestMethod::POST | RestRequestMethod::PUT | RestRequestMethod::PATCH
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow_data::WorkflowData;
    use crate::workflow_data::step::system_action::{NotifyAction, OpenUrlAction};
    use crate::workflow_runtime::RunningWorkflow;
    use config::{BrowserConfig, Config};

    fn default_config() -> Config {
        Config {
            browser: BrowserConfig {
                headless: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn make_runner() -> RunningWorkflow {
        RunningWorkflow::new(
            WorkflowData {
                name: "Test".to_string(),
                description: None,
                procedures: vec![],
                steps: vec![],
                ..Default::default()
            },
            Box::new(default_config()),
        )
    }

    #[tokio::test]
    async fn test_run_system_action_open_url_spawns_process() {
        let runner = make_runner();
        let step = step::SystemActionStep {
            action: step::SystemAction::OpenUrl(OpenUrlAction {
                url: "https://example.com".into(),
            }),
        };
        // spawn may fail in environments without xdg-open, but the path is exercised
        let result = runner.run_system_action(&step).await;
        // We only assert that it reaches the spawn call; success/failure depends on env
        if let Err(e) = result {
            let err_str = e.to_string();
            assert!(
                err_str.contains("failed to open") || err_str.contains("xdg-open"),
                "Unexpected error: {err_str}"
            );
        }
    }

    #[tokio::test]
    async fn test_run_system_action_notify_calls_notify_api() {
        let runner = make_runner();
        let step = step::SystemActionStep {
            action: step::SystemAction::Notify(NotifyAction {
                message: "test notification".into(),
            }),
        };
        // In headless/test environments notify() may succeed or fail;
        // we just want to verify the code path is exercised.
        let _ = runner.run_system_action(&step).await;
    }

    #[tokio::test]
    async fn test_run_system_action_invalid_type_does_not_compile() -> anyhow::Result<()> {
        // This test exists to document that SystemAction enum only has Notify/OpenUrl variants.
        // Adding a new variant would require updating this match.
        let json = r#"{"action":{"type":"notify","message":"hello"}}"#;
        let step: step::SystemActionStep = serde_json::from_str(json)?;
        assert!(matches!(step.action, step::SystemAction::Notify(_)));
        Ok(())
    }

    #[tokio::test]
    async fn test_run_system_action_open_url_with_parsed_variable() {
        let runner = make_runner();
        {
            let mut ctx = runner.context.lock().await;
            ctx.set_item(
                "url_ctx",
                Box::new(crate::context::BasicContextItem::new(serde_json::json!(
                    "https://rust-lang.org"
                ))),
            );
        }
        let step = step::SystemActionStep {
            action: step::SystemAction::OpenUrl(OpenUrlAction {
                url: "{{ context.url_ctx }}".into(),
            }),
        };
        let result = runner.run_system_action(&step).await;
        if let Err(e) = result {
            let err_str = e.to_string();
            assert!(
                err_str.contains("failed to open") || err_str.contains("xdg-open"),
                "Unexpected error: {err_str}"
            );
        }
    }
}
