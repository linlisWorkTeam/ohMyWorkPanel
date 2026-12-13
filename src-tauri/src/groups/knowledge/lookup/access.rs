//! Bind a read to an authentic dispatch. A queued task can be edited, the
//! speaker removed, or an explicit handoff attached before the next turn.
use super::*;
use crate::agents::panel_tools::{self, Tool};
use crate::groups::{completion, conversation};
use crate::workflow::{approval, versions};
use rusqlite::OptionalExtension;

// Refuse quoted or special-purpose material, including user-supplied
// copies of internal control lines. Apply this to historical roots too.
pub(super) fn user_text(text: &str) -> bool {
    !text.trim().is_empty()
        && protocol::plain(text, 256 * 1024)
        && !super::super::requested(text)
        && !text.trim_start().starts_with('/')
        && !text
            .lines()
            .any(|line| line.trim_start().starts_with(['!', '>']))
        && ![
            "[引用消息 ",
            "[转发消息 ",
            "[转述消息 ",
            "[GOAL_CHANGE]",
            "[PROJECT_KNOWLEDGE]",
        ]
        .iter()
        .any(|s| text.contains(s))
}

struct Scope {
    version: String,
    author: String,
    seal: String,
}

fn scope(c: &Connection, t: &TaskRun, web: bool) -> AppResult<Option<Scope>> {
    if t.parent_run_id.is_some() || t.depth != 0 {
        return Ok(None);
    }
    let row=c.query_row(
        "SELECT m.content,u.auth_user_id,u.id,u.created_at,a.kind,a.created_at,
                EXISTS(SELECT 1 FROM mentions WHERE message_id=m.id)
         FROM task_runs r
         JOIN groups g ON g.id=r.group_id
         JOIN messages m ON m.id=r.root_message_id AND m.group_id=r.group_id
         JOIN members u ON u.id=m.sender_member_id AND u.group_id=r.group_id
         JOIN users account ON account.id=u.auth_user_id
         JOIN members a ON a.id=r.agent_member_id AND a.group_id=r.group_id
         LEFT JOIN agent_profiles p ON p.member_id=a.id
         WHERE r.id=?1 AND r.group_id=?2 AND r.agent_member_id=?3 AND r.root_message_id=?4
           AND r.status=?5 AND r.output_message_id IS ?6 AND r.depth=0 AND r.parent_run_id IS NULL
           AND (r.status='queued' OR EXISTS (SELECT 1 FROM messages o WHERE o.id=?6
                AND o.parent_run_id=r.id AND o.group_id=r.group_id AND o.sender_member_id=a.id AND o.status='streaming'))
           AND g.group_kind='project' AND g.is_system=0 AND g.archived=0
           AND m.parent_run_id IS NULL AND m.status='completed'
           AND u.kind='user' AND u.is_active=1 AND u.roster_hidden=0
           AND a.kind IN ('agent','chatbot') AND a.is_active=1 AND a.roster_hidden=0
           AND COALESCE(p.system_locked,0)=0
           AND (g.admin_member_id=a.id OR EXISTS(SELECT 1 FROM mentions WHERE message_id=m.id AND member_id=a.id))
           AND NOT EXISTS(SELECT 1 FROM mentions WHERE message_id=m.id AND member_id<>a.id)
           AND 1=(SELECT COUNT(*) FROM run_events WHERE run_id=r.id AND kind='user_dispatch')
           AND NOT EXISTS(SELECT 1 FROM run_events e WHERE e.run_id=r.id AND
              (e.kind IN ('review_request','review_decision','review_rework','goal_round','goal_change_grant',
               'delegated','delegation_summary','collab_request','collab_result','collab_sent','wave_step',
               'version_precheck','knowledge_request','knowledge_result','handoff_offer','queue_instruction',
               'run_append','queue_terminated','queue_resolved','rule_revised','retry_of','ask_published')
               OR (e.kind='ask_turn' AND CASE WHEN json_valid(e.payload) THEN json_type(e.payload,'$.active') END IS NOT 'false')
               OR (e.kind='handoff_received' AND CASE WHEN json_valid(e.payload) THEN json_type(e.payload,'$.offerId') END IS NOT 'null')))",
        params![t.id,t.group_id,t.agent_member_id,t.root_message_id,t.status,t.output_message_id],
        |r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)?,
               r.get::<_,String>(4)?,r.get::<_,i64>(5)?,r.get::<_,bool>(6)?))
    ).optional().map_err(|e|e.to_string())?;
    let Some((text, author, sender, member_at, kind, agent_at, explicit)) = row else {
        return Ok(None);
    };
    if (!web && author != "seed-user-root") || !user_text(&text) {
        return Ok(None);
    }
    let Ok(Some(version)) = conversation::version(c, &t.group_id, &t.id) else {
        return Ok(None);
    };
    if versions::current(c, &t.group_id).ok().flatten() != Some(version.clone()) {
        return Ok(None);
    }
    let manager = if explicit {
        None
    } else {
        Some(approval::generation(c, &t.group_id)?)
    };
    let seal = digest(&json!([
        web,
        t.id,
        t.group_id,
        t.root_message_id,
        t.agent_member_id,
        version,
        sender,
        member_at,
        author,
        text,
        kind,
        agent_at,
        manager
    ]));
    // Bind the dispatch proof to this member's current permission. The same
    // check runs on every fetch, even after a previous grant is restored.
    let Some(seal) = panel_tools::seal(c, &t.agent_member_id, Tool::ContextLookup, &seal)? else {
        return Ok(None);
    };
    Ok(Some(Scope {
        version,
        author,
        seal,
    }))
}

pub(in crate::groups) fn grant(c: &Connection, id: &str, user: Option<&str>) -> AppResult<()> {
    let t = completion::run_by_id(c, id)?;
    if t.status != "queued" {
        return Ok(());
    }
    if let Some(scope) = scope(c, &t, user.is_some())? {
        if scope.author == user.unwrap_or("seed-user-root") {
            db::insert_run_event(
                c,
                id,
                "context_grant",
                &json!({"proof":scope.seal}).to_string(),
            )?;
        }
    }
    Ok(())
}

pub(super) fn authorized(c: &Connection, t: &TaskRun, web: bool) -> AppResult<Option<String>> {
    if t.status != "running" || t.output_message_id.is_none() {
        return Ok(None);
    }
    let grant: Option<String> = c
        .query_row(
            "SELECT MIN(payload) FROM run_events
        WHERE run_id=?1 AND kind='context_grant' HAVING count(*)=1",
            [&t.id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(proof) = grant else { return Ok(None) };
    Ok(scope(c, t, web)?
        .filter(|s| {
            let expected = json!({"proof":s.seal}).to_string();
            expected == proof
        })
        .map(|s| s.version))
}
