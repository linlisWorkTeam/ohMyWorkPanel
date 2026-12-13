//! An experience authored by an Agent isn't necessarily shared. A reviewed
//! publication stays public after the administrator changes. The index is
//! also a tombstone for damaged receipts, which must not fall back to legacy.
use super::*;
use rusqlite::OptionalExtension;

fn key(entry: &str) -> String {
    format!("knowledge.publisher.{entry}")
}

fn signed(c: &Connection, run: &str, entry: &str) -> AppResult<Option<String>> {
    let source: Option<(i64, String)> = c
        .query_row(
            "SELECT x.updated_at,json_array(x.id,x.group_id,x.source_member_id,x.created_at,
             x.updated_at,x.title,x.content,x.tags,t.id,t.review_status,
             m.id,m.sender_member_id,m.content,o.id,o.content,grant.payload)
         FROM experiences x
         JOIN task_runs t ON t.group_id=x.group_id AND t.agent_member_id=x.source_member_id
         JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
         JOIN messages o ON o.id=t.output_message_id AND o.group_id=t.group_id
           AND o.parent_run_id=t.id AND o.sender_member_id=t.agent_member_id
         JOIN run_events grant ON grant.run_id=t.id AND grant.kind='knowledge_request'
         WHERE t.id=?1 AND x.id=?2 AND t.parent_run_id IS NULL AND t.depth=0
           AND t.status='completed' AND (t.review_status IS NULL OR t.review_status='approved')
           AND m.status='completed' AND m.parent_run_id IS NULL AND o.status='completed'
           AND 1=(SELECT count(*) FROM run_events WHERE run_id=t.id AND kind='knowledge_request')",
            params![run, entry],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(source.map(|(revision, raw)| {
        json!({"entryId":entry,"revision":revision,
         "proof":format!("{:x}",Sha256::digest(raw))})
        .to_string()
    }))
}

pub(in crate::groups::knowledge) fn receipt(
    c: &Connection,
    run: &str,
    entry: Option<&str>,
) -> AppResult<String> {
    let Some(id) = entry else {
        return Ok("{}".into());
    };
    let payload = signed(c, run, id)?.ok_or(STALE)?;
    db::set_setting_str(c, &key(id), run)?;
    Ok(payload)
}

pub(super) fn public(c: &Connection, entry: &str, legacy: bool) -> AppResult<bool> {
    let Some(run) = db::get_setting_str(c, &key(entry))? else {
        return Ok(legacy);
    };
    let actual:Option<String>=c.query_row(
       "SELECT min(payload) FROM run_events WHERE run_id=?1 AND kind='knowledge_result' HAVING count(*)=1",
       [&run],|row|row.get(0)).optional().map_err(|e|e.to_string())?;
    let Some(expected) = signed(c, &run, entry)? else {
        return Ok(false);
    };
    Ok(actual.as_ref() == Some(&expected))
}
