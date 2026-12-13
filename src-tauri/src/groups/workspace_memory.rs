//! Desktop-only legacy memory. Unlike project knowledge, the workspace
//! group.md has no owner. Only this member's own memory.md can follow it.
use crate::{
    db::{self, AppResult},
    models::Group,
};
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};

mod file;

const ERROR: &str = "成员记忆未能完整保留，工作目录没有更改。";
const RECENT: usize = 4;

struct Owner {
    member: String,
    prefix: String,
}

fn owners(c: &Connection, g: &Group, agent: Option<&str>) -> AppResult<Vec<Owner>> {
    let mut stmt = c
        .prepare(
            "SELECT m.id,m.created_at FROM members m JOIN groups g ON g.id=m.group_id
         WHERE g.id=?1 AND g.created_at=?2 AND g.workspace_path=?3
         AND m.kind IN ('agent','chatbot')
         AND (?4 IS NULL OR (m.id=?4 AND m.is_active=1))",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![g.id, g.created_at, g.workspace_path, agent], |r| {
            let member: String = r.get(0)?;
            let at: i64 = r.get(1)?;
            let identity = serde_json::json!([g.id, g.created_at, member, at]).to_string();
            let prefix = format!("workspace.memory.v1.{:x}.", Sha256::digest(identity));
            Ok(Owner { member, prefix })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

impl Owner {
    // The encrypted payload authenticates its entire random storage key.
    // Never trust a setting copied into a different member's namespace.
    fn visit(&self, c: &Connection, mut stop: impl FnMut(String) -> bool) -> AppResult<()> {
        let mut stmt = c
            .prepare("SELECT key,value FROM app_settings WHERE key GLOB ?1 ORDER BY rowid DESC")
            .map_err(|_| ERROR)?;
        let mut rows = stmt
            .query([format!("{}*", self.prefix)])
            .map_err(|_| ERROR)?;
        while let Some(row) = rows.next().map_err(|_| ERROR)? {
            let key: String = row.get(0).map_err(|_| ERROR)?;
            let encrypted: String = row.get(1).map_err(|_| ERROR)?;
            let raw = db::decrypt_retained_knowledge(c, &encrypted)?;
            let (bound, text): (String, String) = serde_json::from_str(&raw).map_err(|_| ERROR)?;
            if bound != key {
                return Err(ERROR.into());
            }
            if stop(text) {
                break;
            }
        }
        Ok(())
    }

    fn save(&self, c: &Connection, text: &str) -> AppResult<()> {
        let mut duplicate = false;
        self.visit(c, |previous| {
            duplicate = previous == text;
            duplicate
        })?;
        if duplicate {
            return Ok(());
        }
        let key = format!("{}{}", self.prefix, db::id());
        let raw = serde_json::to_string(&(&key, text)).map_err(|_| ERROR)?;
        let encrypted = db::encrypt_retained_knowledge(c, &raw)?;
        let changed = c
            .execute(
                "INSERT INTO app_settings(key,value) VALUES(?1,?2)",
                params![key, encrypted],
            )
            .map_err(|_| ERROR)?;
        if changed != 1 || db::get_setting_str(c, &key)?.as_ref() != Some(&encrypted) {
            return Err(ERROR.into());
        }
        Ok(())
    }
}

// Called under the existing workspace write transaction before updating
// groups.workspace_path. Never create files in the old or new workspace.
pub(crate) fn retain(c: &Connection, former: &Group) -> AppResult<()> {
    for owner in owners(c, former, None)? {
        if let Some(text) = file::note(&former.workspace_path, &owner.member)? {
            owner.save(c, &text)?;
        }
    }
    Ok(())
}

pub(crate) fn excerpt(c: &Connection, group: &Group, agent_id: &str, limit: usize) -> String {
    const LABEL: &str = "Agent 记忆摘要：\n";
    let budget = limit.saturating_sub(LABEL.chars().count());
    if budget == 0 {
        return String::new();
    }
    let Some(owner) = owners(c, group, Some(agent_id))
        .ok()
        .and_then(|mut rows| rows.pop())
    else {
        return String::new();
    };
    let mut notes = Vec::new();
    if let Ok(Some(current)) = file::note(&group.workspace_path, &owner.member) {
        notes.push(current);
    }
    // A damaged snapshot never makes a different member or the shared
    // group file a fallback. Previously verified notes remain usable.
    let _ = owner.visit(c, |text| {
        if !notes.iter().any(|t| t.trim() == text.trim()) {
            notes.push(text);
        }
        notes.len() >= RECENT
    });
    if notes.is_empty() {
        return String::new();
    }
    notes.truncate(budget.div_ceil(2));
    let mut remaining = budget - (notes.len() - 1);
    let mut output = String::from(LABEL);
    for (i, note) in notes.iter().enumerate() {
        if i != 0 {
            output.push('\n');
        }
        let size = remaining / (notes.len() - i);
        let slice: String = note.trim().chars().take(size).collect();
        remaining -= slice.chars().count();
        output.push_str(&slice);
    }
    output
}

#[cfg(test)]
mod tests;
