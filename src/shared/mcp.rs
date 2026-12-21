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
            write_antigravity_config(dir, &config)?;
        }
    }
    Ok(())
}

fn write_antigravity_config(dir: &Path, config: &Value) -> Result<()> {
    let folder = dir.join(".agents");
    std::fs::create_dir(&folder)?;
    std::fs::write(folder.join("mcp_config.json"), serde_json::to_vec(config)?)?;
    Ok(())
}

/// Prepares the Relay-owned folder where Antigravity's console signs in to MCP servers.
/// The folder stays the same so Antigravity asks to trust it once rather than on every
/// setup. It holds only the current server list: no project hooks or user files.
pub(super) fn antigravity_setup_workspace(base: &Path, servers: &[Server]) -> Result<PathBuf> {
    ensure!(!servers.is_empty(), "Add an Antigravity MCP server first");
    for server in servers {
        server.validate()?;
        ensure!(
            server.agent == Agent::Gemini,
            "MCP server belongs to a different provider"
        );
    }
    let dir = base.join("antigravity-mcp-setup");
    std::fs::create_dir_all(&dir)?;
    for path in [&dir, &dir.join(".agents")] {
        match std::fs::symlink_metadata(path) {
            Ok(meta) => {
                use std::os::windows::fs::MetadataExt;
                ensure!(
                    meta.is_dir() && meta.file_attributes() & 0x400 == 0,
                    "Link or junction in MCP setup folder: {}",
                    path.display()
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    let config = dir.join(".agents");
    if config.exists() {
        std::fs::remove_dir_all(&config)?;
    }
    // Use the same config as a Relay turn.
    configure(
        &mut Command::new(Agent::Gemini.exe()),
        Agent::Gemini,
        &dir,
        servers,
    )?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravity_setup_uses_an_isolated_workspace_and_validated_servers() {
        let server = Server {
            agent: Agent::Gemini,
            name: "docs".into(),
            url: "https://example.com/mcp".into(),
        };
        let base = tempfile::tempdir().unwrap();
        let workspace =
            antigravity_setup_workspace(base.path(), std::slice::from_ref(&server)).unwrap();
        let path = workspace.join(".agents/mcp_config.json");
        let config: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            config,
            json!({"mcpServers":{"docs":{"serverUrl":server.url}}})
        );
        // The folder is reused so trust persists, and removed servers do not linger.
        let other = Server {
            name: "other".into(),
            ..server.clone()
        };
        let again = antigravity_setup_workspace(base.path(), std::slice::from_ref(&other)).unwrap();
        assert_eq!(again, workspace);
        let config: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            config,
            json!({"mcpServers":{"other":{"serverUrl":server.url}}})
        );
        assert_eq!(std::fs::read_dir(&workspace).unwrap().count(), 1);
        let mut invalid = server;
        invalid.agent = Agent::Claude;
        assert!(antigravity_setup_workspace(base.path(), &[invalid]).is_err());
        assert!(
            path.exists(),
            "A rejected setup keeps the last valid config"
        );
    }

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
