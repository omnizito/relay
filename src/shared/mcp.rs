use super::*;
use std::{path::Path, process::Command};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub(super) struct Server {
    pub(super) agent: Agent,
    pub(super) name: String,
    pub(super) url: String,
}

impl Server {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.is_empty()
                && self.name.len() <= 48
                && self
                    .name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'_'),
            "Use 1–48 letters, digits or underscores for the server name"
        );
        let url = tauri::Url::parse(&self.url).context("Enter a valid server URL")?;
        ensure!(
            url.scheme() == "https"
                || (url.scheme() == "http"
                    && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))),
            "Use HTTPS or a local HTTP endpoint"
        );
        ensure!(
            self.url.len() <= 2048
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none()
                && url.query().is_none(),
            "Use a server URL without credentials, query parameters or fragments"
        );
        Ok(())
    }
}

pub(super) fn configure(
    cmd: &mut Command,
    agent: Agent,
    dir: &Path,
    servers: &[Server],
) -> Result<()> {
    if servers.is_empty() {
        return Ok(());
    }
    let mut entries = serde_json::Map::new();
    for server in servers {
        server.validate()?;
        ensure!(
            server.agent == agent,
            "MCP server belongs to a different provider"
        );
        match agent {
            Agent::ChatGpt => {
                let url = serde_json::to_string(&server.url)?;
                cmd.args(["-c", &format!("mcp_servers.{}.url={url}", server.name)]);
            }
            Agent::Claude => {
                entries.insert(server.name.clone(), json!({"type":"http","url":server.url}));
                cmd.args(["--allowedTools", &format!("mcp__{}__*", server.name)]);
            }
            Agent::Gemini => {
                entries.insert(server.name.clone(), json!({"serverUrl":server.url}));
            }
        }
    }
    let config = json!({"mcpServers": entries});
    match agent {
        Agent::ChatGpt => (),
        Agent::Claude => {
            let file = dir.join("relay-mcp.json");
            std::fs::write(&file, serde_json::to_vec(&config)?)?;
            cmd.arg("--mcp-config").arg(file);
        }
        Agent::Gemini => {
            let folder = dir.join(".agents");
            std::fs::create_dir(&folder)?;
            std::fs::write(folder.join("mcp_config.json"), serde_json::to_vec(&config)?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepares_only_the_selected_providers_remote_config() {
        for agent in AGENTS {
            let dir = tempfile::tempdir().unwrap();
            let server = Server {
                agent,
                name: "docs".into(),
                url: "https://example.com/mcp".into(),
            };
            let mut command = Command::new(agent.exe());
            configure(&mut command, agent, dir.path(), &[server.clone()]).unwrap();
            let args = command
                .get_args()
                .map(|arg| arg.to_string_lossy())
                .collect::<Vec<_>>();
            match agent {
                Agent::ChatGpt => assert!(
                    args.contains(&r#"mcp_servers.docs.url="https://example.com/mcp""#.into())
                ),
                Agent::Claude | Agent::Gemini => {
                    let (file, key) = if agent == Agent::Claude {
                        assert!(args.contains(&"mcp__docs__*".into()));
                        ("relay-mcp.json", "url")
                    } else {
                        (".agents/mcp_config.json", "serverUrl")
                    };
                    let value: Value =
                        serde_json::from_slice(&std::fs::read(dir.path().join(file)).unwrap())
                            .unwrap();
                    assert_eq!(value["mcpServers"]["docs"][key], server.url);
                }
            }
        }
    }
}
