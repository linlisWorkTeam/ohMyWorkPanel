//! Dispatch eligibility and explicit, non-inference checks. An unknown CLI
//! is not an observed failure. Editing a model cannot repair a missing CLI.
use crate::{
    adapters::{chatbot, manifest, runner},
    db::{self, AppResult},
};
use rusqlite::{params, Connection, OptionalExtension};

fn configured(c: &Connection, id: &str, adapter: &str) -> bool {
    let Ok(Some(key)) = db::get_agent_api_key(c, id) else {
        return false;
    };
    if key.trim().is_empty() || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Ok(url) = db::get_agent_api_url(c, id) else {
        return false;
    };
    let Ok(base) = chatbot::resolve_base_url(adapter, url.as_deref()) else {
        return false;
    };
    let Ok(parsed) = base.parse::<axum::http::Uri>() else {
        return false;
    };
    matches!(parsed.scheme_str(), Some("http" | "https"))
        && parsed.host().is_some_and(|host| !host.is_empty())
        && parsed.authority().is_some_and(|a| {
            !a.as_str().contains('@')
                && (Some(a.as_str()) == parsed.host() || parsed.port_u16().is_some_and(|p| p != 0))
        })
        && parsed.query().is_none()
        && !base.contains(['#', '\\'])
}

pub(crate) fn require(c: &Connection, id: &str) -> AppResult<()> {
    db::require_supported_executor(c, id)?;
    // Older mock-only rows have no profile or provider. Do not infer
    // installation or login from an absent runtime_status.
    let row: Option<(String, String, bool)> = c
        .query_row(
            "SELECT p.runtime_status,p.adapter,m.kind='chatbot'
         FROM agent_profiles p JOIN members m ON m.id=p.member_id WHERE p.member_id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some((status, adapter, bot)) = row {
        if matches!(status.as_str(), "unavailable" | "missing" | "disabled")
            || (bot && chatbot::is_chatbot_adapter(&adapter) && !configured(c, id, &adapter))
        {
            return Err(db::UNAVAILABLE.into());
        }
    }
    Ok(())
}

// API settings have no observable bearing on whether a CLI is installed.
// Only recompute the status of a ChatBot whose own key or base URL changed.
pub(crate) fn refresh_bot(c: &Connection, id: &str) -> AppResult<()> {
    let adapter: Option<String> = c
        .query_row(
            "SELECT p.adapter FROM agent_profiles p JOIN members m ON m.id=p.member_id
         WHERE m.kind='chatbot' AND p.member_id=?1 AND p.runtime_status!='disabled'",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(adapter) = adapter.filter(|s| chatbot::is_chatbot_adapter(s)) {
        store(c, id, configured(c, id, &adapter))?;
    }
    Ok(())
}

fn store(c: &Connection, id: &str, ready: bool) -> AppResult<String> {
    let status = if ready { "ready" } else { "unavailable" };
    let changed = c
        .execute(
            "UPDATE agent_profiles SET runtime_status=?1, updated_at=?2 WHERE member_id=?3",
            params![status, db::now(), id],
        )
        .map_err(|e| e.to_string())?;
    if changed != 1 {
        return Err("未能保存成员检测结果。".into());
    }
    Ok(status.into())
}

#[derive(PartialEq, Eq)]
pub(crate) struct Probe {
    pub group: String,
    pub adapter: String,
    pub executable: Option<String>,
    pub local: Option<bool>,
    updated: i64,
}

pub(crate) fn probe(c: &Connection, id: &str) -> AppResult<Probe> {
    db::assert_member_mutable(c, id)?;
    db::require_supported_executor(c, id)?;
    let (mut probe, bot) = c
        .query_row(
            "SELECT m.group_id,p.adapter,p.executable_path,p.updated_at,m.kind='chatbot'
        FROM agent_profiles p JOIN members m ON m.id=p.member_id
        JOIN groups g ON g.id=m.group_id WHERE m.id=?1 AND m.kind IN ('agent','chatbot')
          AND m.is_active=1 AND m.roster_hidden=0 AND p.system_locked=0
          AND g.archived=0 AND g.is_system=0 AND p.runtime_status!='disabled'",
            [id],
            |r| {
                Ok((
                    Probe {
                        group: r.get(0)?,
                        adapter: r.get(1)?,
                        executable: r.get(2)?,
                        updated: r.get(3)?,
                        local: None,
                    },
                    r.get::<_, bool>(4)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("无权检测此成员。")?;
    if bot {
        probe.local =
            Some(chatbot::is_chatbot_adapter(&probe.adapter) && configured(c, id, &probe.adapter));
    } else if probe.adapter == "mock" {
        probe.local = Some(true);
    }
    Ok(probe)
}

impl Probe {
    pub(crate) fn web_ready(&self) -> bool {
        self.local.unwrap_or_else(|| {
            manifest::candidates(&self.adapter).is_ok_and(|names| runner::has_tool(&names))
        })
    }

    pub(crate) fn save(&self, c: &Connection, id: &str, ready: bool) -> AppResult<String> {
        db::edit_group_config(c, || {
            if probe(c, id)? != *self {
                return Err("成员配置已更改，请重新检测。".into());
            }
            store(c, id, ready)
        })
    }
}
