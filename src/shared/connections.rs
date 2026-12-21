use super::*;
use std::{os::windows::fs::MetadataExt, process::Command};

pub(super) fn apps_url(agent: Agent) -> &'static str {
    match agent {
        Agent::ChatGpt => "https://chatgpt.com/plugins",
        Agent::Claude => "https://claude.ai/customize/connectors",
        Agent::Gemini => "https://antigravity.google/docs/marketplace/",
    }
}

pub(super) fn installed(agent: Agent) -> Result<Value> {
    if agent == Agent::ChatGpt
        && let Ok(rows) =
            codex_stream::installed_plugins().and_then(|response| codex_installed_rows(&response))
    {
        return Ok(rows);
    }
    let response = agent
        .query(None, &["plugin", "list", "--json"])
        .map_err(|_| anyhow::anyhow!("Could not read the provider’s installed plugins"))?;
    ensure!(
        response.status.success(),
        "The provider did not return an installed plugin list"
    );
    installed_rows(agent, &serde_json::from_slice(&response.stdout)?)
}

fn codex_installed_rows(response: &Value) -> Result<Value> {
    let marketplaces = response["marketplaces"]
        .as_array()
        .context("Unsupported Codex plugin inventory")?;
    let plugins = marketplaces
        .iter()
        .filter_map(|marketplace| marketplace["plugins"].as_array())
        .flatten()
        .filter(|plugin| plugin["installed"] == true)
        .filter_map(|plugin| plugin_row(plugin, "id"))
        .collect::<Vec<_>>();
    Ok(json!(plugins))
}

fn plugin_row(row: &Value, id_field: &str) -> Option<Value> {
    let id = row.get(id_field)?.as_str()?;
    Some(json!({
        "id": id,
        "name": row["name"].as_str().unwrap_or(id),
        "enabled": row["enabled"].as_bool(),
    }))
}

fn installed_rows(agent: Agent, response: &Value) -> Result<Value> {
    let rows = if agent == Agent::ChatGpt {
        &response["installed"]
    } else {
        response
    };
    let rows = rows
        .as_array()
        .context("Unsupported provider plugin list")?;
    let id_field = match agent {
        Agent::ChatGpt => "pluginId",
        Agent::Claude => "id",
        Agent::Gemini => "name",
    };
    let plugins = rows
        .iter()
        .filter_map(|row| plugin_row(row, id_field))
        .collect::<Vec<_>>();
    Ok(json!(plugins))
}

pub(super) fn install_args(agent: Agent, id: &str) -> Result<[&str; 3]> {
    let valid_part = |part: &str| {
        part.as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            && part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    };
    ensure!(
        id.len() <= 150
            && id.split_once('@').map_or_else(
                || agent != Agent::ChatGpt && valid_part(id),
                |(plugin, marketplace)| valid_part(plugin) && valid_part(marketplace)
            ),
        "Enter a marketplace plugin ID such as name@marketplace"
    );
    Ok([
        "plugin",
        if agent == Agent::ChatGpt {
            "add"
        } else {
            "install"
        },
        id,
    ])
}

pub(super) fn launch(agent: Agent, plugin: Option<&str>) -> Result<()> {
    let folder = crate::data_dir()
        .context("Relay data folder unavailable")?
        .join("Provider Connections");
    std::fs::create_dir_all(&folder)?;
    ensure!(
        std::fs::symlink_metadata(&folder)?.file_attributes() & 0x400 == 0
            && folder.read_dir()?.next().is_none(),
        "Relay’s provider setup folder must be an empty local directory"
    );
    let install;
    let args = if let Some(plugin) = plugin {
        install = install_args(agent, plugin)?;
        &install[..]
    } else {
        &[]
    };
    agent.open_console(args, &folder)
}

pub(super) fn configure(cmd: &mut Command, agent: Agent, enabled: bool, has_mcp: bool) {
    match agent {
        Agent::ChatGpt if !enabled => {
            cmd.arg("--ignore-user-config");
        }
        Agent::Claude if enabled => {
            cmd.args(["--setting-sources", "user", "--permission-mode", "dontAsk"]);
        }
        Agent::Claude => {
            cmd.arg("--strict-mcp-config");
            if has_mcp {
                cmd.args(["--setting-sources", "", "--permission-mode", "dontAsk"]);
            } else {
                cmd.arg("--safe-mode");
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_inventory_returns_only_installed_plugins_across_marketplaces() {
        let response = json!({"marketplaces":[
            {"plugins":[
                {"id":"docs@work","name":"Docs","installed":true,"enabled":false,"source":"private"},
                {"id":"extra@work","name":"Extra","installed":false,"enabled":false}
            ]},
            {"plugins":[{"id":"calendar@personal","installed":true,"enabled":true}]}
        ]});
        assert_eq!(
            codex_installed_rows(&response).unwrap(),
            json!([
                {"id":"docs@work","name":"Docs","enabled":false},
                {"id":"calendar@personal","name":"calendar@personal","enabled":true}
            ])
        );
    }

    #[test]
    fn normalizes_installed_plugins_without_exposing_provider_paths() {
        let results = [
            json!({"installed":[{"pluginId":"docs@market","name":"Docs","enabled":true,"installPath":"private"}]}),
            json!([{"id":"docs@market","enabled":true,"installPath":"private"}]),
            json!([{"name":"docs","enabled":true,"path":"private"}]),
        ];
        for (agent, fixture) in AGENTS.into_iter().zip(results) {
            let rows = installed_rows(agent, &fixture).unwrap();
            assert_eq!(rows[0]["enabled"], true);
            assert_eq!(rows[0].as_object().unwrap().len(), 3);
            assert!(!rows.to_string().contains("private"));
        }
    }

    #[test]
    fn maps_marketplace_ids_without_accepting_flags_paths_or_commands() {
        assert_eq!(
            install_args(Agent::ChatGpt, "docs@official").unwrap(),
            ["plugin", "add", "docs@official"]
        );
        assert_eq!(
            install_args(Agent::Claude, "docs@official").unwrap(),
            ["plugin", "install", "docs@official"]
        );
        assert_eq!(
            install_args(Agent::Gemini, "docs").unwrap(),
            ["plugin", "install", "docs"]
        );
        for id in [
            "--yes",
            "../plugin",
            "plugin;run",
            "docs@--source",
            "docs@official@second",
        ] {
            assert!(
                AGENTS
                    .into_iter()
                    .all(|agent| install_args(agent, id).is_err())
            );
        }
    }

    #[test]
    fn profile_connections_require_opt_in() {
        for (agent, flag) in [
            (Agent::ChatGpt, "--ignore-user-config"),
            (Agent::Claude, "--strict-mcp-config"),
        ] {
            let mut off = Command::new(agent.exe());
            configure(&mut off, agent, false, false);
            assert!(off.get_args().any(|arg| arg == flag));
            let mut on = Command::new(agent.exe());
            configure(&mut on, agent, true, true);
            assert!(!on.get_args().any(|arg| arg == flag));
        }
    }
}
