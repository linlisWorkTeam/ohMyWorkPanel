//! The administrator can publish only the knowledge change requested by
//! the original project member. No shared workspace files are involved.
mod authority;
pub(crate) mod lookup;
mod protocol;
#[cfg(test)]
mod tests;
pub(crate) use authority::prompt;
pub(super) use authority::{capture, permit};
pub(crate) use protocol::{control, preview};

use crate::{
    db::{self, AppResult},
    models::TaskRun,
};
use rusqlite::{params, Connection};

const STALE: &str = "项目知识请求已过期或无权访问，请刷新项目知识后重新发送。";
const FAILED: &str = "项目知识未变更。请核对请求和管理员答复后重试。";

pub(crate) fn marked(c: &Connection, id: &str) -> AppResult<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='knowledge_request')",
        [id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(super) fn requested(text: &str) -> bool {
    protocol::request(text).is_some()
}

fn apply(
    c: &Connection,
    t: &TaskRun,
    request: protocol::Request,
    reply: protocol::Reply,
) -> AppResult<(&'static str, Option<String>)> {
    if reply.request_id != t.id || reply.action != request.action {
        return Ok((FAILED, None));
    }
    let group = &t.group_id;
    let author = &t.agent_member_id;
    match (request.target, reply.entry) {
        (None, Some(data)) => {
            let id =
                db::insert_experience(c, group, author, &data.title, &data.content, &data.tags)?;
            Ok(("项目知识已新增。", Some(id)))
        }
        (Some((id, revision)), Some(data)) => {
            let ts = revision.checked_add(1).ok_or(STALE)?.max(db::now());
            let affected=c.execute("UPDATE experiences SET source_member_id=?1,title=?2,content=?3,tags=?4,updated_at=?5
                WHERE id=?6 AND group_id=?7 AND updated_at=?8",
                params![author,data.title,data.content,data.tags,ts,id,group,revision]).map_err(|e|e.to_string())?;
            Ok(if affected == 1 {
                ("项目知识已修改。", Some(id))
            } else {
                (STALE, None)
            })
        }
        (Some((id, revision)), None) => {
            let affected = c
                .execute(
                    "DELETE FROM experiences WHERE id=?1 AND group_id=?2 AND updated_at=?3",
                    params![id, group, revision],
                )
                .map_err(|e| e.to_string())?;
            Ok((
                if affected == 1 {
                    "项目知识已删除。"
                } else {
                    STALE
                },
                None,
            ))
        }
        _ => Ok((FAILED, None)),
    }
}

fn record(c: &Connection, t: &TaskRun, message: &str, entry: Option<&str>) -> AppResult<()> {
    if c.execute("UPDATE messages SET content=?1 WHERE id=?2 AND parent_run_id=?3 AND sender_member_id=?4 AND group_id=?5 AND status='completed'",
      params![message,t.output_message_id,t.id,t.agent_member_id,t.group_id]).map_err(|e|e.to_string())?!=1{
        return Err(STALE.into());
    }
    let receipt = lookup::receipt(c, &t.id, entry)?;
    db::insert_run_event(c, &t.id, "knowledge_result", &receipt)
}

pub(super) fn rejected(c: &Connection, t: &TaskRun) -> AppResult<()> {
    record(c, t, "项目知识未变更。审核未通过，请核对后重新发送。", None)
}

// Called only by the completion transaction after all reviews have passed.
// A marked turn cannot authorize unrelated commands, even when malformed.
pub(super) fn publish(c: &Connection, t: &TaskRun, text: &str) -> AppResult<bool> {
    let active = marked(c, &t.id)?;
    if !active && !control(text) {
        return Ok(false);
    }
    if t.status != "completed" || t.review_status.as_deref().is_some_and(|s| s != "approved") {
        return Ok(true);
    }
    let done: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='knowledge_result')",
            [&t.id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if done {
        return Ok(true);
    }
    // Re-read the exact approved final. A stale scheduler argument or a
    // different output must not gain authority from an otherwise valid run.
    let stored = super::completion::run_by_id(c, &t.id)?;
    if stored.status != "completed"
        || stored
            .review_status
            .as_deref()
            .is_some_and(|s| s != "approved")
        || stored.output_message_id != t.output_message_id
        || super::completion::final_output(c, &stored)? != text
    {
        return Ok(true);
    }
    let t = &stored;
    let (public, entry) = if !active {
        (FAILED, None)
    } else if let Some(ctx) = authority::check(c, t)? {
        if let Some(reply) = protocol::reply(text) {
            apply(c, t, ctx.request, reply)?
        } else if protocol::plain_reply(text, &t.id) && text != "已完成。" {
            (text, None)
        } else {
            (FAILED, None)
        }
    } else {
        (STALE, None)
    };
    record(c, t, public, entry.as_deref())?;
    Ok(true)
}
