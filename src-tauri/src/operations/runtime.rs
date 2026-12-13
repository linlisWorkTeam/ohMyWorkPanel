//! The monitor reuses dispatch file checks, without executing a CLI or
//! changing the stored status. No user, member or path leaves this module.
use crate::{adapters::manifest, agents::availability, db::AppResult};
use rusqlite::Connection;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    online_users: Option<usize>,
    runner_supported: bool,
    tools: Vec<Tool>,
}

#[derive(Serialize)]
struct Tool {
    id: String,
    name: String,
    installed: bool,
    members: usize,
    blocked: usize,
}

pub struct Inventory {
    web: bool,
    profiles: Vec<(String, Option<String>, bool)>,
}

pub(crate) fn inventory(c: &Connection, web: bool) -> AppResult<Inventory> {
    let mut stmt = c.prepare(
        "SELECT p.adapter, p.executable_path, p.runtime_status IN ('disabled','unavailable','missing')
         FROM agent_profiles p JOIN members m ON m.id=p.member_id
         JOIN groups g ON g.id=m.group_id
         WHERE m.kind='agent' AND m.is_active=1 AND m.roster_hidden=0
           AND g.archived=0 AND g.is_system=0 AND g.group_kind='project'"
    ).map_err(|e|e.to_string())?;
    let profiles = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    Ok(Inventory { web, profiles })
}

impl Inventory {
    pub(crate) async fn inspect(self) -> AppResult<Report> {
        tokio::task::spawn_blocking(move || self.detect(availability::cli_present))
            .await
            .map_err(|_| "无法检查执行环境。".to_string())
    }

    fn detect(self, check: impl Fn(&str, Option<&str>, bool) -> bool) -> Report {
        let mut tools = Vec::new();
        for item in manifest::builtin_catalog()
            .into_iter()
            .filter(|i| i.id != "mock")
        {
            let installed = check(&item.id, None, self.web);
            let mut tool = Tool {
                id: item.id,
                name: item.display_name,
                installed,
                members: 0,
                blocked: 0,
            };
            let mut cache = HashMap::new();
            for (adapter, path, disabled) in &self.profiles {
                if adapter != &tool.id {
                    continue;
                }
                tool.members += 1;
                let ok = !disabled
                    && match path.as_deref().filter(|s| !s.trim().is_empty()) {
                        None => installed,
                        Some(path) => *cache
                            .entry(path)
                            .or_insert_with(|| check(adapter, Some(path), self.web)),
                    };
                if !ok {
                    tool.blocked += 1;
                }
            }
            tools.push(tool);
        }
        Report {
            tools,
            online_users: None,
            runner_supported: !self.web || cfg!(target_os = "linux"),
        }
    }
}

impl Report {
    pub(crate) fn with_users(mut self, count: usize) -> Self {
        self.online_users = Some(count);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn configured_files_and_disabled_members_are_independent_of_default_install() {
        let sample = Inventory {
            web: false,
            profiles: vec![
                ("opencode".into(), Some("private".into()), false),
                ("opencode".into(), None, false),
                ("opencode".into(), Some("private".into()), true),
                ("codex".into(), Some("absent".into()), false),
            ],
        }
        .detect(|id, path, web| {
            assert!(!web);
            match path {
                Some(path) => path == "private",
                None => id == "codex",
            }
        });
        let row = |id: &str| {
            let tool = sample.tools.iter().find(|t| t.id == id).unwrap();
            (tool.installed, tool.members, tool.blocked)
        };
        assert_eq!(row("opencode"), (false, 3, 2));
        assert_eq!(row("codex"), (true, 1, 1));
        assert!(sample.online_users.is_none());
        assert!(!serde_json::to_string(&sample).unwrap().contains("private"));
    }
}
