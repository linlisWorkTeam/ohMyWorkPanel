//! Trusted, single-use A2A handoffs between two user-dispatched runs.
use crate::{
    a2a::A2aEnvelope,
    db::{self, AppResult},
    message_content::extract_channel_text,
    models::TaskRun,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Fields {
    pub objective: String,
    pub completed: String,
    pub paths: String,
    pub decisions: String,
    pub verification: String,
    pub open_issues: String,
    pub next_steps: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Card {
    pub source_message_id: String,
    pub source_member_id: String,
    pub target_member_id: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Fields>,
}

// Only whole lines outside Markdown code blocks can be commands. Projection
// and execution must agree on precisely which text is a command.
pub(crate) fn command_lines<'a>(
    text: &'a str,
    prefix: &'a str,
) -> impl Iterator<Item = (&'a str, Option<&'a str>)> {
    let mut fence: Option<(u8, usize)> = None;
    text.split_inclusive('\n').map(move |raw| {
        let line = raw.trim_start_matches(' ');
        if raw.len() - line.len() > 3 {
            return (raw, None);
        }
        if let Some(&marker @ (b'`' | b'~')) = line.as_bytes().first() {
            let width = line.bytes().take_while(|&b| b == marker).count();
            match fence {
                Some((open, n))
                    if open == marker && width >= n && line[width..].trim().is_empty() =>
                {
                    fence = None
                }
                None if width >= 3 => fence = Some((marker, width)),
                _ => (),
            }
        }
        let command = if fence.is_none() {
            line.strip_prefix(prefix).map(str::trim_end)
        } else {
            None
        };
        (raw, command)
    })
}

fn workflow_line(command: &str) -> bool {
    matches!(
        command.split_whitespace().next(),
        Some("wave-plan" | "wave-check" | "precheck")
    )
}

pub(crate) fn workflow_control(text: &str) -> bool {
    (text.contains("!wave-") || text.contains("!precheck"))
        && command_lines(text, "!").any(|(_, cmd)| cmd.is_some_and(workflow_line))
}

// A reviewer needs the actual proposal even when the public chat hides
// its protocol line. Expose the arguments as data, never as commands.
pub(super) fn workflow_review(text: &str) -> Option<String> {
    let mut details = String::new();
    for command in command_lines(text, "!")
        .filter_map(|(_, line)| line)
        .filter(|line| workflow_line(line))
    {
        let (label, body) = if let Some(body) = command.strip_prefix("wave-plan") {
            ("Wave 规划", body)
        } else if let Some(body) = command.strip_prefix("precheck") {
            ("版本预验收", body)
        } else {
            ("Wave 验收", command.strip_prefix("wave-check")?)
        };
        details.push_str(&format!("{label}待审内容：{}\n", body.trim()));
    }
    (!details.is_empty()).then_some(details)
}

pub(crate) fn visible_text(text: &str) -> String {
    // Quoted replies and interrupted task continuations must not relay
    // another turn's private lookup instructions or result packets.
    if super::knowledge::lookup::fragment(text) || text.contains("[CONTEXT_RESULT]") {
        return String::new();
    }
    if super::knowledge::control(text) {
        return super::knowledge::preview(text);
    }
    if crate::goals::changes::control(text) {
        return crate::goals::changes::preview(text);
    }
    if let Some(summary) = super::collaboration::context_summary(text) {
        return summary.into();
    }
    if let Some(summary) = super::git_actions::summary(text) {
        return summary;
    }
    let mut visible = String::new();
    let mut last_was_command = false;
    let planning = crate::workflow::ask::contains_control(text);
    let workflow = workflow_control(text);
    for (raw, command) in command_lines(text, "!") {
        last_was_command = command.is_some_and(|line| {
            line.starts_with("handoff ")
                || line.starts_with("git ")
                || line.starts_with("delivery ")
                || line.starts_with("version ")
                || line.starts_with("ask ")
                || line.starts_with("roadmap ")
                || (workflow && workflow_line(line))
                || ((planning || workflow)
                    && (line.starts_with("review @") || line.starts_with("delegate @")))
                || line.starts_with("rework ")
        });
        if !last_was_command {
            visible.push_str(raw);
        }
    }
    if last_was_command {
        visible.truncate(visible.trim_end_matches(['\r', '\n']).len());
    }
    if planning && !workflow && visible.trim().is_empty() {
        return crate::workflow::ask::fallback(text);
    }
    visible
}

const SKILL: &str = "agent.handoff";
const MAX_BYTES: usize = 8 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    target: String,
    required: bool,
    fields: Option<Fields>,
}

impl Fields {
    fn valid(&self) -> bool {
        [
            &self.objective,
            &self.completed,
            &self.paths,
            &self.decisions,
            &self.verification,
            &self.open_issues,
            &self.next_steps,
        ]
        .iter()
        .all(|s| !s.trim().is_empty() && !s.contains('\0'))
    }
}

// No role can be established by a message marker alone. Recheck both ends
// on every read. In particular SQLite's individual foreign keys cannot ensure
// that a run, its input, its output and both senders belong to the same group.
const DISPATCHES: &str = "
WITH RECURSIVE scopes AS (
    SELECT b.run_id, COUNT(*) AS n, MAX(v.id) AS version
    FROM run_events b JOIN task_runs t ON t.id=b.run_id AND t.group_id=?1
    LEFT JOIN project_versions v ON v.group_id=t.group_id AND v.id=
        CASE WHEN json_valid(b.payload) THEN json_extract(b.payload,'$.versionId') END
    WHERE b.kind='version_binding' GROUP BY b.run_id
), candidates AS (
    SELECT r.id,r.rowid AS seq,r.agent_member_id AS member,r.status,r.review_status,scope.version,
           (a.roster_hidden=0 AND a.is_active=1) AS visible,
           r.root_message_id AS root,r.output_message_id AS output,
           i.rowid AS request_pos,i.content AS request,a.display_name AS name
    FROM task_runs r
    LEFT JOIN scopes scope ON scope.run_id=r.id
    JOIN messages i ON i.id=r.root_message_id AND i.group_id=r.group_id
    JOIN members u ON u.id=i.sender_member_id AND u.group_id=r.group_id
    JOIN members a ON a.id=r.agent_member_id AND a.group_id=r.group_id
    WHERE r.group_id=?1 AND r.parent_run_id IS NULL AND r.depth=0
      AND (scope.run_id IS NULL OR (scope.n=1 AND scope.version IS NOT NULL))
      AND i.status='completed' AND i.parent_run_id IS NULL AND u.kind='user'
      AND a.kind IN ('agent','chatbot')
      AND r.id IN (SELECT run_id FROM run_events WHERE kind='user_dispatch')
      AND r.id NOT IN (SELECT run_id FROM run_events WHERE kind IN ('wave_step','version_precheck'))
), retries AS (
    SELECT e.run_id, count(*) AS n,
           max(CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.runId') END) AS prior
    FROM run_events e JOIN candidates r ON r.id=e.run_id WHERE e.kind='retry_of' GROUP BY e.run_id
), positions(id,pos,recipient) AS (
    -- Retry rows are appended after the waiting teammates. Keep dispatch
    -- order but never transfer an addressed receipt to a replacement.
    SELECT c.id,c.seq,c.id FROM candidates c LEFT JOIN retries e ON e.run_id=c.id WHERE e.run_id IS NULL
    UNION ALL
    SELECT c.id,p.pos,CASE WHEN c.member=old.member THEN p.recipient END
    FROM positions p JOIN candidates old ON old.id=p.id
    JOIN retries e ON e.prior=old.id AND e.n=1
    JOIN candidates c ON c.id=e.run_id AND c.seq>old.seq AND c.root=old.root AND c.version IS old.version
    WHERE c.member=old.member OR EXISTS(
        SELECT 1 FROM run_events done WHERE done.run_id=old.id AND done.kind='queue_resolved'
          AND CASE WHEN json_valid(done.payload) THEN json_extract(done.payload,'$.runId')=c.id
                   AND json_extract(done.payload,'$.action')='retry' ELSE 0 END)
), direct AS (
    SELECT c.*,p.pos,p.recipient FROM candidates c JOIN positions p ON p.id=c.id WHERE c.visible
), completed AS (
    SELECT r.*,o.content AS reply FROM direct r
    JOIN messages o ON o.id=r.output AND o.group_id=?1 AND o.parent_run_id=r.id
      AND o.sender_member_id=r.member AND o.status='completed'
    WHERE r.status='completed' AND (r.review_status IS NULL OR r.review_status='approved')
      AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=r.id AND kind='queue_terminated')
)";

/// Never guess between identically named teammates or route to a locked governance identity.
pub(super) fn target(conn: &Connection, group: &str, name: &str) -> AppResult<Option<String>> {
    conn.query_row(
        "SELECT min(m.id) FROM members m LEFT JOIN agent_profiles p ON p.member_id=m.id
         WHERE m.group_id=?1 AND m.display_name=?2 AND m.kind IN ('agent','chatbot')
           AND m.is_active=1 AND m.roster_hidden=0 AND COALESCE(p.system_locked,0)=0
         HAVING count(*)=1 AND NOT EXISTS(SELECT 1 FROM app_settings WHERE key='member.retiring.'||m.id)",
        params![group, name],
        |r| r.get(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

/// Called inside the transaction completing the sender. The envelope's source,
/// session, group and target are all host identifiers, never values from JSON.
pub(crate) fn record(conn: &Connection, run: &TaskRun, final_text: &str) -> AppResult<()> {
    if !final_text.contains("!handoff ") || run.parent_run_id.is_some() {
        return Ok(());
    }
    let Some(message) = &run.output_message_id else {
        return Ok(());
    };
    let stored: Option<String> = conn
        .query_row(
            &format!(
                "{DISPATCHES}
          SELECT reply FROM completed WHERE id=?2 AND member=?3 AND root=?4 AND output=?5
            AND NOT EXISTS (SELECT 1 FROM run_events WHERE run_id=?2 AND kind='handoff_offer')"
            ),
            params![
                run.group_id,
                run.id,
                run.agent_member_id,
                run.root_message_id,
                message
            ],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(stored) = stored else {
        return Ok(());
    };
    if extract_channel_text(&stored, "final").trim() != final_text.trim() {
        return Ok(());
    }
    let mut decisions = BTreeMap::new();
    for text in command_lines(final_text, "!handoff ").filter_map(|(_, cmd)| cmd) {
        // Recover only the intended recipient if the seven-field body is invalid.
        #[derive(Deserialize)]
        struct Address {
            target: String,
        }
        let Ok(address) = serde_json::from_str::<Address>(text) else {
            continue;
        };
        let Some(target) = target(conn, &run.group_id, &address.target)? else {
            continue;
        };
        if target == run.agent_member_id {
            continue;
        }
        let command = (text.len() <= MAX_BYTES)
            .then(|| serde_json::from_str::<Command>(text).ok())
            .flatten();
        let decision = match command {
            Some(Command {
                target,
                required: false,
                fields: None,
            }) if target == address.target => ("declined", None),
            Some(Command {
                target,
                required: true,
                fields: Some(fields),
            }) if target == address.target && fields.valid() => ("delivered", Some(fields)),
            _ => ("invalid", None),
        };
        // Ambiguous duplicate commands must not disclose either body.
        decisions
            .entry(target)
            .and_modify(|d| *d = ("invalid", None))
            .or_insert(decision);
    }
    for (target, (status, fields)) in decisions {
        let card = Card {
            source_message_id: message.clone(),
            source_member_id: run.agent_member_id.clone(),
            target_member_id: target.clone(),
            status: status.into(),
            fields,
        };
        let envelope = A2aEnvelope {
            skill: SKILL.into(),
            group_id: run.group_id.clone(),
            session_id: Some(run.id.clone()),
            source: Some(run.agent_member_id.clone()),
            target: Some(target),
            payload: serde_json::to_value(card).map_err(|e| e.to_string())?,
        };
        db::insert_run_event(
            conn,
            &run.id,
            "handoff_offer",
            &serde_json::to_string(&envelope).map_err(|e| e.to_string())?,
        )?;
    }
    Ok(())
}

/// Bind before the claim commits, including when the following run was already
/// queued before the sender finished. No binding can jump over an earlier
/// independent dispatch to this recipient or read a later user request.
pub(crate) fn receive(conn: &Connection, run_id: &str) -> AppResult<()> {
    let group: Option<String> = conn.query_row(
        "SELECT group_id FROM task_runs WHERE id=?1 AND status IN ('running','queued')
         AND NOT EXISTS (SELECT 1 FROM run_events WHERE run_id=?1 AND kind IN ('retry_of','handoff_received'))",
        [run_id], |r| r.get(0),
    ).optional().map_err(|e|e.to_string())?;
    let Some(group) = group else {
        return Ok(());
    };
    let mut query = conn
        .prepare(&format!(
            "{DISPATCHES},
        recipient AS (SELECT * FROM direct WHERE id=?2 AND recipient=id)
        SELECT d.pos,d.id,d.request,NULL FROM recipient t
        JOIN direct d ON d.version IS t.version AND d.member=t.member AND d.pos<=t.pos AND d.recipient=d.id
        UNION ALL
        SELECT s.pos,s.id,NULL,e.id FROM recipient t
        JOIN completed s ON s.version IS t.version AND s.member<>t.member AND s.pos<t.pos AND s.request_pos<=t.request_pos
        LEFT JOIN run_events e ON e.run_id=s.id AND e.kind='handoff_offer'
          AND CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.target') END=t.member
        ORDER BY 1 DESC"
        ))
        .map_err(|e| e.to_string())?;
    let mut rows = query
        .query(params![group, run_id])
        .map_err(|e| e.to_string())?;
    let mut offers = Vec::new();
    let mut fallback = None;
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let id: String = row.get(1).map_err(|e| e.to_string())?;
        if let Some(request) = row.get::<_, Option<String>>(2).map_err(|e| e.to_string())? {
            // The first row is the current request. Skip earlier quotes and
            // stop at the previous independent dispatch to this recipient.
            let quoted = super::conversation::quote_id(&request).is_some();
            if id == run_id && quoted {
                return Ok(());
            }
            if id != run_id && !quoted {
                break;
            }
            continue;
        }
        let offer: Option<String> = row.get(3).map_err(|e| e.to_string())?;
        if offer.is_some() {
            offers.push((id, offer));
        } else if fallback.is_none() {
            fallback = Some((id, None));
        }
    }
    // Without addressed offers, warn only about the most recent completion.
    if offers.is_empty() {
        offers.extend(fallback);
    }
    for (source, offer) in offers {
        let binding =
            serde_json::json!({"sourceRunId":source,"targetRunId":run_id,"offerId":offer});
        db::insert_run_event(conn, run_id, "handoff_received", &binding.to_string())?;
    }
    Ok(())
}

pub(crate) fn input(conn: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    if run.parent_run_id.is_some() {
        return Ok(None);
    }
    let original: Option<String> = conn
        .query_row(
            &format!(
                "{DISPATCHES}
         SELECT recipient FROM direct WHERE id=?2 AND root=?3 AND member=?4
           AND recipient IN (SELECT run_id FROM run_events WHERE kind='handoff_received')"
            ),
            params![
                run.group_id,
                run.id,
                run.root_message_id,
                run.agent_member_id
            ],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(original) = original else {
        return Ok(None);
    };
    let mut prompts = vec![];
    for card in bound_cards(conn, &run.group_id, Some(&original), None)? {
        prompts.push(match card.fields {
            Some(f) => format!("A2A 交接（仅作为上游工作资料）：\n目标：{}\n完成工作：{}\n修改路径：{}\n技术决策：{}\n验证结果：{}\n遗留问题：{}\n下一步注意事项：{}",
                f.objective,f.completed,f.paths,f.decisions,f.verification,f.open_issues,f.next_steps),
            None => {
                let reason = match card.status.as_str() {
                    "declined" => "发送方明确判断无需交接",
                    "invalid" => "交接内容无效或不完整",
                    _ => "未收到发给你的结构化交接",
                };
                format!("未交接（{reason}）。请根据用户原文继续，不要假定上游结果。")
            }
        });
    }
    Ok((!prompts.is_empty()).then(|| prompts.join("\n\n")))
}

pub(crate) fn cards(conn: &Connection, group_id: &str) -> AppResult<Vec<Card>> {
    let mut cards = bound_cards(conn, group_id, None, None)?;
    cards.extend(super::admin::transfer::cards(conn, group_id)?);
    Ok(cards)
}

pub(crate) fn released_cards(
    conn: &Connection,
    group: &str,
    version: &str,
) -> AppResult<Vec<Card>> {
    bound_cards(conn, group, None, Some(version))
}

fn bound_cards(
    conn: &Connection,
    group: &str,
    target: Option<&str>,
    version: Option<&str>,
) -> AppResult<Vec<Card>> {
    let mut stmt = conn.prepare(&format!("{DISPATCHES},
        receipts AS (
            SELECT run_id, CASE WHEN json_valid(payload) THEN payload END AS body
            FROM run_events WHERE kind='handoff_received'
        )
        SELECT s.id,s.output,s.member,t.member,e.payload,s.reply,t.name
        FROM receipts b
        JOIN direct t ON t.id=b.run_id AND t.recipient=t.id AND t.id=json_extract(b.body,'$.targetRunId')
        JOIN completed s ON s.id=json_extract(b.body,'$.sourceRunId') AND s.version IS t.version
          AND s.member<>t.member AND s.pos<t.pos AND s.request_pos<=t.request_pos
        LEFT JOIN run_events e ON e.id=json_extract(b.body,'$.offerId') AND e.run_id=s.id AND e.kind='handoff_offer'
        WHERE (?2 IS NULL OR t.id=?2)
          AND (?3 IS NULL OR (s.version=?3 AND t.id IN (SELECT id FROM completed)))
        ORDER BY t.pos,s.pos")).map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map(params![group, target, version], |r| {
            let sender: String = r.get(0)?;
            let mut card = Card {
                source_message_id: r.get(1)?,
                source_member_id: r.get(2)?,
                target_member_id: r.get(3)?,
                status: "missing".into(),
                fields: None,
            };
            if let Some(raw) = r.get::<_, Option<String>>(4)? {
                card.status = "invalid".into();
                if let Some(valid) = checked_offer(&raw, group, &sender, &card) {
                    if version.is_none()
                        || matches_output(&r.get::<_, String>(5)?, &r.get::<_, String>(6)?, &valid)
                    {
                        return Ok(valid);
                    }
                }
            }
            Ok(card)
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

// Archiving a delivery for another version must not promote an orphaned
// receipt or a replaced message. Recheck the one addressed final command.
fn matches_output(raw: &str, recipient: &str, card: &Card) -> bool {
    let final_text = extract_channel_text(raw, "final");
    let mut matches = command_lines(&final_text, "!handoff ")
        .filter_map(|(_, line)| line)
        .filter(|line| line.len() <= MAX_BYTES)
        .filter_map(|line| serde_json::from_str::<Command>(line).ok())
        .filter(|cmd| cmd.target == recipient);
    matches
        .next()
        .is_some_and(|cmd| cmd.required && cmd.fields == card.fields)
        && matches.next().is_none()
}

fn checked_offer(raw: &str, group: &str, sender: &str, expected: &Card) -> Option<Card> {
    let envelope: A2aEnvelope = serde_json::from_str(raw).ok()?;
    if envelope.skill != SKILL
        || envelope.group_id != group
        || envelope.session_id.as_deref() != Some(sender)
        || envelope.source.as_ref() != Some(&expected.source_member_id)
        || envelope.target.as_ref() != Some(&expected.target_member_id)
    {
        return None;
    }
    let card: Card = serde_json::from_value(envelope.payload).ok()?;
    if card.source_member_id != expected.source_member_id
        || card.target_member_id != expected.target_member_id
        || card.source_message_id != expected.source_message_id
    {
        return None;
    }
    match (&*card.status, &card.fields) {
        ("delivered", Some(fields))
            if fields.valid() && serde_json::to_vec(fields).ok()?.len() <= MAX_BYTES =>
        {
            Some(card)
        }
        ("declined" | "invalid", None) => Some(card),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use rusqlite::params;

    const VALID: &str = r#"!handoff {"target":"B","required":true,"fields":{"objective":"check","completed":"only-for-b","paths":"无","decisions":"无","verification":"CI passed","openIssues":"无","nextSteps":"review"}}"#;

    fn fixture() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES
             ('g','Project','.','u',1),('other','Other','.','v',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at) VALUES
             ('u','g','user','Owner','','',1),('a','g','agent','A','','',1),
             ('b','g','agent','B','','',1),('c','g','agent','B Plus','','',1),
             ('v','other','user','Owner','','',1),('x','other','agent','B','','',1);
             INSERT INTO messages VALUES
             ('m1','g','u',NULL,'first','completed',1),('m2','g','u',NULL,'second','completed',1),
             ('m3','g','u',NULL,'third','completed',1),('x1','other','v',NULL,'foreign','completed',1);",
        ).unwrap();
        (file, conn)
    }

    fn dispatch(conn: &Connection, root: &str, agent: &str) -> TaskRun {
        let group = if agent == "x" { "other" } else { "g" };
        let id = db::create_task_run(conn, group, root, agent, None, 0).unwrap();
        db::insert_run_event(conn, &id, "user_dispatch", "{}").unwrap();
        conn.query_row(
            &format!("{} WHERE id=?1", db::RUN_SELECT),
            [id],
            db::run_from_row,
        )
        .unwrap()
    }

    fn finish(conn: &Connection, mut run: TaskRun, content: &str) -> TaskRun {
        let message = db::id();
        conn.execute(
            "INSERT INTO messages VALUES(?1,?2,?3,?4,?5,'completed',1)",
            params![message, run.group_id, run.agent_member_id, run.id, content],
        )
        .unwrap();
        conn.execute(
            "UPDATE task_runs SET status='completed',output_message_id=?2 WHERE id=?1",
            params![run.id, message],
        )
        .unwrap();
        run.output_message_id = Some(message);
        record(conn, &run, content).unwrap();
        run
    }

    #[test]
    fn cross_group_names_and_unrelated_intervening_tasks_cannot_consume_an_offer() {
        let (_file, conn) = fixture();
        let source = finish(&conn, dispatch(&conn, "m1", "a"), VALID);
        let foreign = dispatch(&conn, "x1", "x");
        receive(&conn, &foreign.id).unwrap();
        assert!(input(&conn, &foreign).unwrap().is_none());
        let c = dispatch(&conn, "m2", "c");
        receive(&conn, &c.id).unwrap();
        assert!(input(&conn, &c).unwrap().unwrap().contains("未交接"));
        finish(&conn, c, "unrelated");
        let b = dispatch(&conn, "m3", "b");
        receive(&conn, &b.id).unwrap();
        assert!(input(&conn, &b).unwrap().unwrap().contains("only-for-b"));
        let mut forged = b.clone();
        forged.group_id = "other".into();
        assert!(input(&conn, &forged).unwrap().is_none());
        assert!(cards(&conn, "other").unwrap().is_empty());
        conn.execute(
            "UPDATE run_events SET payload=json_set(payload,'$.groupId','other')
                      WHERE run_id=?1 AND kind='handoff_offer'",
            [&source.id],
        )
        .unwrap();
        let warning = input(&conn, &b).unwrap().unwrap();
        assert!(warning.contains("未交接") && !warning.contains("only-for-b"));
        conn.execute(
            "UPDATE messages SET sender_member_id='x' WHERE id=?1",
            [source.output_message_id.unwrap()],
        )
        .unwrap();
        assert!(input(&conn, &b).unwrap().is_none());
        assert!(cards(&conn, "g").unwrap().is_empty());
    }

    #[test]
    fn retry_uses_only_its_original_handoff_and_does_not_consume_the_next_one() {
        let (_file, conn) = fixture();
        finish(&conn, dispatch(&conn, "m1", "a"), VALID);
        let b = dispatch(&conn, "m1", "b");
        receive(&conn, &b.id).unwrap();
        finish(
            &conn,
            dispatch(&conn, "m2", "a"),
            &VALID.replace("only-for-b", "new-decision"),
        );
        let (id, _) = db::retry_run(&conn, &b.id).unwrap().unwrap();
        let retry = TaskRun { id, ..b };
        receive(&conn, &retry.id).unwrap();
        let prompt = input(&conn, &retry).unwrap().unwrap();
        assert!(prompt.contains("only-for-b") && !prompt.contains("new-decision"));
        let next = dispatch(&conn, "m3", "b");
        receive(&conn, &next.id).unwrap();
        let prompt = input(&conn, &next).unwrap().unwrap();
        assert!(!prompt.contains("only-for-b") && prompt.contains("new-decision"));
        assert_eq!(cards(&conn, "g").unwrap().len(), 2);
    }

    #[test]
    fn retry_sources_require_one_consistent_lineage_even_when_the_receipt_exists() {
        for broken in [
            "duplicate",
            "foreign_root",
            "version",
            "cycle",
            "other_agent",
        ] {
            let (_file, c) = fixture();
            let first = dispatch(&c, "m1", "a");
            let target = dispatch(&c, "m1", "b");
            c.execute(
                "UPDATE task_runs SET status='failed' WHERE id=?1",
                [&first.id],
            )
            .unwrap();
            let (id, _) = db::retry_run(&c, &first.id).unwrap().unwrap();
            let retry = TaskRun {
                id: id.clone(),
                ..first.clone()
            };
            let done = finish(&c, retry, VALID);
            receive(&c, &target.id).unwrap();
            assert!(input(&c, &target).unwrap().unwrap().contains("only-for-b"));
            match broken {
                "duplicate" => db::insert_run_event(&c, &id, "retry_of", "{}").unwrap(),
                "foreign_root" => {
                    c.execute(
                        "UPDATE task_runs SET root_message_id='m2' WHERE id=?1",
                        [&first.id],
                    )
                    .unwrap();
                }
                "version" => {
                    c.execute_batch("INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
                        VALUES('another','g','other','draft','planning',1,1)").unwrap();
                    db::insert_run_event(
                        &c,
                        &first.id,
                        "version_binding",
                        r#"{"versionId":"another"}"#,
                    )
                    .unwrap();
                }
                "cycle" => db::insert_run_event(
                    &c,
                    &first.id,
                    "retry_of",
                    &serde_json::json!({"runId":done.id}).to_string(),
                )
                .unwrap(),
                _ => {
                    c.execute(
                        "UPDATE task_runs SET agent_member_id='b' WHERE id=?1",
                        [&first.id],
                    )
                    .unwrap();
                }
            }
            assert!(input(&c, &target).unwrap().is_none(), "{broken}");
            assert!(cards(&c, "g").unwrap().is_empty(), "{broken}");
        }
    }

    #[test]
    fn ignored_background_and_future_roots_cannot_be_used_as_sources() {
        let (_file, conn) = fixture();
        let job = dispatch(&conn, "m1", "a");
        conn.execute(
            "DELETE FROM run_events WHERE run_id=?1 AND kind='user_dispatch'",
            [&job.id],
        )
        .unwrap();
        finish(&conn, job, VALID);
        finish(&conn, dispatch(&conn, "m3", "a"), VALID);
        let earlier = dispatch(&conn, "m2", "b");
        receive(&conn, &earlier.id).unwrap();
        assert!(input(&conn, &earlier).unwrap().is_none());
        assert!(cards(&conn, "g").unwrap().is_empty());
    }

    #[test]
    fn only_a_complete_quote_can_defer_an_addressed_handoff() {
        for (message, linked) in [
            ("[引用消息 id] 示例\n继续", false),
            ("[引用消息 id]", false),
            ("[引用消息 ]\n继续", false),
            ("[引用消息 a b]\n继续", false),
            ("[引用消息 id]\r\n继续", true),
        ] {
            let (_file, c) = fixture();
            finish(&c, dispatch(&c, "m1", "a"), VALID);
            c.execute("UPDATE messages SET content=?1 WHERE id='m2'", [message])
                .unwrap();
            let first = dispatch(&c, "m2", "b");
            let later = dispatch(&c, "m3", "b");
            let has_offer = |task: &TaskRun| {
                receive(&c, &task.id).unwrap();
                input(&c, task)
                    .unwrap()
                    .is_some_and(|p| p.contains("only-for-b"))
            };
            assert_eq!(
                (has_offer(&first), has_offer(&later)),
                (!linked, linked),
                "{message}"
            );
            assert_eq!(cards(&c, "g").unwrap().len(), 1);
        }
    }

    #[test]
    fn quoted_replies_do_not_consume_pending_handoffs() {
        let (_file, conn) = fixture();
        let a = finish(&conn, dispatch(&conn, "m1", "a"), VALID);
        let quote = format!("[引用消息 {}]\ncontinue", a.output_message_id.unwrap());
        conn.execute("UPDATE messages SET content=?1 WHERE id='m2'", [quote])
            .unwrap();
        let linked = dispatch(&conn, "m2", "b");
        receive(&conn, &linked.id).unwrap();
        assert!(input(&conn, &linked).unwrap().is_none());
        let b = dispatch(&conn, "m3", "b");
        receive(&conn, &b.id).unwrap();
        assert!(input(&conn, &b).unwrap().unwrap().contains("only-for-b"));
    }

    #[test]
    fn ordered_handoff_is_bound_once_after_restart_without_dispatching_anyone() {
        let (file, conn) = fixture();
        let a = dispatch(&conn, "m1", "a");
        let b = dispatch(&conn, "m1", "b");
        receive(&conn, &a.id).unwrap();
        assert!(input(&conn, &a).unwrap().is_none());
        let reply = format!("private\n{VALID}");
        let source = finish(&conn, a, &reply);
        record(&conn, &source, &reply).unwrap();
        drop(conn);
        let conn = db::open_db(file.path()).unwrap();
        receive(&conn, &b.id).unwrap();
        receive(&conn, &b.id).unwrap();
        let prompt = input(&conn, &b).unwrap().unwrap();
        assert!(prompt.contains("only-for-b") && !prompt.contains("private"));
        let list = cards(&conn, "g").unwrap();
        assert_eq!(list.len(), 1);
        let card = serde_json::to_value(&list[0]).unwrap();
        assert_eq!(card["sourceMessageId"], source.output_message_id.unwrap());
        assert_eq!(card["targetMemberId"], "b");
        assert_eq!(card["status"], "delivered");
        assert_eq!(card["fields"]["nextSteps"], "review");
        assert_eq!(db::get_runs(&conn, "g").unwrap().len(), 2);
        let later = dispatch(&conn, "m2", "b");
        receive(&conn, &later.id).unwrap();
        assert!(input(&conn, &later).unwrap().is_none());
    }

    #[test]
    fn refusal_invalid_and_missing_are_warnings_without_private_fields() {
        for (text, status, reason) in [
            ("private", "missing", "未交接"),
            (
                r#"!handoff {"target":"B","required":false}"#,
                "declined",
                "无需交接",
            ),
            (
                r#"!handoff {"target":"B","required":true,"fields":{"objective":"private"}}"#,
                "invalid",
                "未交接",
            ),
            (&VALID.replace("check", "  "), "invalid", "未交接"),
            (&format!("{VALID}\n{VALID}"), "invalid", "未交接"),
        ] {
            let (_file, conn) = fixture();
            finish(&conn, dispatch(&conn, "m1", "a"), text);
            let b = dispatch(&conn, "m2", "b");
            receive(&conn, &b.id).unwrap();
            let warning = input(&conn, &b).unwrap().unwrap();
            assert!(warning.contains(reason), "{warning}");
            let list = cards(&conn, "g").unwrap();
            assert_eq!(list[0].status, status);
            assert!(list[0].fields.is_none());
            assert!(!warning.contains("private") && !warning.contains("only-for-b"));
        }
    }

    #[test]
    fn control_lines_in_fenced_or_indented_code_are_plain_examples() {
        let examples =
            format!("prefix {VALID}\n```json\n{VALID}\n```\n~~~\n{VALID}\n~~~\n    {VALID}");
        assert_eq!(visible_text(&format!("{examples}\n{VALID}")), examples);
        let (_file, conn) = fixture();
        finish(&conn, dispatch(&conn, "m1", "a"), &examples);
        let b = dispatch(&conn, "m1", "b");
        receive(&conn, &b.id).unwrap();
        assert_eq!(cards(&conn, "g").unwrap()[0].status, "missing");
    }

    #[test]
    fn pending_offers_never_cross_releases_and_legacy_dispatches_still_match() {
        let (_file, c) = fixture();
        c.execute_batch("INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
           VALUES('one','g','one','draft','planning',1,1),('two','g','two','draft','planning',2,2);").unwrap();
        let source = dispatch(&c, "m1", "a");
        db::insert_run_event(&c, &source.id, "version_binding", r#"{"versionId":"one"}"#).unwrap();
        finish(&c, source, VALID);
        let target = dispatch(&c, "m2", "b");
        db::insert_run_event(&c, &target.id, "version_binding", r#"{"versionId":"two"}"#).unwrap();
        receive(&c, &target.id).unwrap();
        assert!(input(&c, &target).unwrap().is_none());
        assert!(cards(&c, "g").unwrap().is_empty());
        let (_file, c) = fixture();
        finish(&c, dispatch(&c, "m1", "a"), VALID);
        let target = dispatch(&c, "m2", "b");
        receive(&c, &target.id).unwrap();
        assert!(input(&c, &target).unwrap().is_some());
        assert_eq!(cards(&c, "g").unwrap()[0].status, "delivered");
    }
}
