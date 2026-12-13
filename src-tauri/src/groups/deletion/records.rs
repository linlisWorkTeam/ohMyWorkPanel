//! All identifiers below are owned by the project, never by its workspace,
//! display name, account or adapter. The caller holds the deletion write lock.
use crate::{
    db::{self, AppResult},
    models::Experience,
};
use rusqlite::{params, Transaction};
use sha2::{Digest, Sha256};

const CONFLICT: &str = "发现跨群关联，请核对原项目记录后再删除。";
const INCOMPLETE: &str = "项目记录未能完整清理，删除已取消。";

// Some old databases have no foreign keys. Even on a current database
// CASCADE (votes / invites) and SET NULL (features) silently modify peers.
// Check both directions, without rejecting unrelated historical mismatches.
pub(super) fn check(tx: &Transaction<'_>, id: &str) -> AppResult<()> {
    const GROUPS: &str = "(SELECT id AS group_id,owner_member_id,admin_member_id FROM groups)";
    const TASKS: &str =
        "(SELECT t.id,f.group_id FROM feature_tasks t JOIN features f ON f.id=t.feature_id)";
    for (source, columns, target) in [
        (GROUPS, "s.owner_member_id,s.admin_member_id", "members"),
        ("group_invites", "s.member_id", "members"),
        ("messages", "s.sender_member_id", "members"),
        ("messages", "s.parent_run_id", "task_runs"),
        (
            "task_runs",
            "s.root_message_id,s.output_message_id",
            "messages",
        ),
        (
            "task_runs",
            "s.agent_member_id,s.reviewer_member_id",
            "members",
        ),
        ("task_runs", "s.parent_run_id", "task_runs"),
        ("task_runs", "s.wave_id", "waves"),
        ("task_runs", "s.version_id", "project_versions"),
        ("experiences", "s.source_member_id", "members"),
        ("features", "s.assignee_member_id", "members"),
        ("features", "s.target_roadmap_item_id", "roadmap_items"),
        (
            "roadmap_orchestrations",
            "s.roadmap_item_id",
            "roadmap_items",
        ),
        ("roadmap_orchestrations", "s.cursor_feature_id", "features"),
        ("roadmap_orchestrations", "s.cursor_task_id", TASKS),
        ("roadmap_orchestrations", "s.current_run_id", "task_runs"),
        ("project_versions", "s.requester_member_id", "members"),
        ("waves", "s.version_id", "project_versions"),
        (
            "content_campaigns",
            "s.planner_run_id,s.writer_run_id",
            "task_runs",
        ),
        (
            "content_campaigns",
            "s.requested_by,s.planner_agent_id,s.writer_agent_id,s.feedback_by,s.approved_by",
            "members",
        ),
    ] {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM {source} s JOIN {target} t ON t.id IN ({columns})
             WHERE (s.group_id IS ?1) <> (t.group_id IS ?1))"
        );
        reject_crossed(tx, id, &sql)?;
    }
    for table in ["mentions", "message_feedback"] {
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM {table} x
             LEFT JOIN messages m ON m.id=x.message_id LEFT JOIN members a ON a.id=x.member_id
             WHERE (m.group_id IS ?1) <> (a.group_id IS ?1))"
        );
        reject_crossed(tx, id, &sql)?;
    }
    Ok(())
}

fn reject_crossed(tx: &Transaction<'_>, id: &str, sql: &str) -> AppResult<()> {
    let conflict: bool = tx
        .query_row(sql, [id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if conflict {
        return Err(CONFLICT.into());
    }
    Ok(())
}

struct Receipt {
    key: String,
    digest: [u8; 32],
}

// Stream the entire table slice. The searchable query_experiences API
// intentionally caps its results and is not a complete preservation source.
fn retain_knowledge(tx: &Transaction<'_>, id: &str) -> AppResult<Vec<Receipt>> {
    let mut receipts = Vec::new();
    let mut rows = tx
        .prepare(
            "SELECT id,group_id,source_member_id,title,content,tags,created_at,updated_at
         FROM experiences WHERE group_id=?1",
        )
        .map_err(|e| e.to_string())?;
    let entries = rows
        .query_map([id], |row| {
            Ok(Experience {
                id: row.get(0)?,
                group_id: row.get(1)?,
                source_member_id: row.get(2)?,
                title: row.get(3)?,
                content: row.get(4)?,
                tags: row.get(5)?,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
            })
        })
        .map_err(|e| e.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let key = format!("retired.knowledge.{}.{id}.{}", id.len(), entry.id);
        let json = serde_json::to_string(&entry).map_err(|e| e.to_string())?;
        let encrypted = db::encrypt_retained_knowledge(tx, &json)?;
        let stored = tx
            .execute(
                "INSERT OR ABORT INTO app_settings(key,value) VALUES(?1,?2)",
                params![key, encrypted],
            )
            .map_err(|_| INCOMPLETE)?;
        if stored != 1 {
            return Err(INCOMPLETE.into());
        }
        receipts.push(Receipt {
            key,
            digest: Sha256::digest(encrypted).into(),
        });
    }
    Ok(receipts)
}

// Delete children explicitly before their parents. On older releases even
// members and agent profiles may lack cascades. An ignored write must fail
// while its parent IDs are still resolvable.
pub(super) fn purge(tx: &Transaction<'_>, id: &str) -> AppResult<()> {
    let retained = retain_knowledge(tx, id)?;
    const GROUP: &str = "group_id=?1";
    const MESSAGE: &str = "message_id IN (SELECT id FROM messages WHERE group_id=?1)";
    const MEMBER: &str = "member_id IN (SELECT id FROM members WHERE group_id=?1)";
    for (table, scope) in [
        (
            "goal_rounds",
            "goal_id IN (SELECT id FROM goals WHERE group_id=?1)",
        ),
        ("goals", GROUP),
        ("roadmap_orchestrations", GROUP),
        ("content_campaigns", GROUP),
        (
            "feature_tasks",
            "feature_id IN (SELECT id FROM features WHERE group_id=?1)",
        ),
        ("features", GROUP),
        ("roadmap_items", GROUP),
        (
            "run_events",
            "run_id IN (SELECT id FROM task_runs WHERE group_id=?1)",
        ),
        ("task_runs", GROUP),
        ("mentions", MESSAGE),
        ("message_feedback", MESSAGE),
        ("message_attachments", MESSAGE),
        ("messages", GROUP),
        ("waves", GROUP),
        ("project_versions", GROUP),
        ("group_read_cursors", GROUP),
        ("chat_context_summaries", GROUP),
        ("group_invites", GROUP),
        ("group_extensions", GROUP),
        ("experiences", GROUP),
        ("agent_profiles", MEMBER),
        ("connecter_provider_profiles", MEMBER),
        ("members", GROUP),
        ("groups", "id=?1"),
    ] {
        let removed = tx
            .execute(&format!("DELETE FROM {table} WHERE {scope}"), [id])
            .map_err(|e| e.to_string())?;
        let remains: bool = tx
            .query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE {scope})"),
                [id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if remains || (table == "groups" && removed != 1) {
            return Err(INCOMPLETE.into());
        }
    }
    // Verify after the last cascade, while a rollback can still restore
    // both the original knowledge and every other project record.
    for receipt in retained {
        let value = db::get_setting_str(tx, &receipt.key)?.ok_or(INCOMPLETE)?;
        let digest: [u8; 32] = Sha256::digest(value).into();
        if digest != receipt.digest {
            return Err(INCOMPLETE.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
