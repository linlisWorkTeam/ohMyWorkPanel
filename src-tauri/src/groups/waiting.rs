//! Private, explicitly resumed requests while a project has no current version.
use super::{
    conversation,
    dispatch::{
        self, Dispatch, SendError,
        SendError::{Denied, Invalid, Missing, Storage},
    },
};
use crate::{db, models::Group, release_drain, workflow};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Input {
    pub sender_member_id: String,
    pub content: String,
    #[serde(default)]
    pub mention_member_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Waiting {
    pub id: String,
    pub group_id: String,
    pub sender_member_id: String,
    pub content: String,
    pub mention_member_ids: Vec<String>,
    pub target_member_ids: Vec<String>,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    request: Waiting,
    author: String,
    source: String,
    last_version_id: String,
    quote_fingerprint: Option<String>,
    manager_generation: Option<String>,
}

struct Inbox {
    member: String,
    entries: Vec<Saved>,
}

const PREFIX: &str = "waiting.requests.";

fn key(member: &str) -> String {
    format!("{PREFIX}{member}")
}

// Membership IDs are unique across all groups. The saved author is checked
// separately, so changing an account binding never grants the new user access.
impl Inbox {
    fn open(c: &Connection, group: &str, actor: &str) -> Result<Self, SendError> {
        super::guide_access::require_visible(c, group).map_err(Denied)?;
        let (member, raw): (String, Option<String>) = c
            .query_row(
                "SELECT m.id,s.value FROM members m JOIN users u ON u.id=m.auth_user_id
             JOIN groups g ON g.id=m.group_id
             LEFT JOIN app_settings s ON s.key=?3||m.id
             WHERE m.group_id=?1 AND m.auth_user_id=?2 AND m.kind='user'
                AND m.is_active=1 AND m.roster_hidden=0
                AND NOT EXISTS(SELECT 1 FROM app_settings
                   WHERE key='web_account_status:'||u.id AND value IN ('disabled','deleted'))
             ORDER BY m.rowid LIMIT 1",
                params![group, actor, PREFIX],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or_else(|| Denied("请以本群有效成员身份访问待发送需求。".into()))?;
        let mut entries: Vec<Saved> = serde_json::from_str(raw.as_deref().unwrap_or("[]"))
            .map_err(|_| Storage("读取待发送需求失败。".into()))?;
        entries.retain(|e| {
            e.author == actor && e.request.sender_member_id == member && e.request.group_id == group
        });
        Ok(Self { member, entries })
    }

    fn take(&mut self, id: &str) -> Result<Saved, SendError> {
        let i = self
            .entries
            .iter()
            .position(|e| e.request.id == id)
            .ok_or_else(|| Missing("没有找到待发送需求，可能已经发送或撤销。".into()))?;
        Ok(self.entries.remove(i))
    }

    fn persist(&self, c: &Connection) -> Result<(), SendError> {
        if self.entries.is_empty() {
            return forget(c, &self.member).map_err(Storage);
        }
        let value = serde_json::to_string(&self.entries).map_err(|e| Storage(e.to_string()))?;
        db::set_setting_str(c, &key(&self.member), &value).map_err(Storage)
    }
}

// Called from both removal paths before the membership can be reused.
pub(super) fn forget(c: &Connection, member: &str) -> db::AppResult<()> {
    c.execute("DELETE FROM app_settings WHERE key=?1", [key(member)])
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn project(c: &Connection, group: &str) -> Result<Group, SendError> {
    let g = db::get_group(c, group).map_err(Missing)?;
    if g.archived {
        return Err(Invalid(db::ARCHIVED_WORK.into()));
    }
    if g.group_kind != "project" || g.is_system {
        return Err(Invalid("只有未归档的项目群可以暂存或发送需求。".into()));
    }
    Ok(g)
}

fn quote_fingerprint(
    c: &Connection,
    group: &str,
    content: &str,
) -> Result<Option<String>, SendError> {
    let quote = conversation::quote_id(content);
    let body = if quote.is_some() {
        content.split_once('\n').map_or("", |(_, body)| body)
    } else {
        content
    }
    .trim();
    if body.is_empty() || body.starts_with('/') || body.starts_with("[引用消息 ") {
        return Err(Invalid("请填写普通执行需求，不能暂存空消息或命令。".into()));
    }
    let Some(id) = quote else { return Ok(None) };
    // Bind the quoted public text and author without making a private copy
    // of the reply, its reasoning channel or any files.
    let (sender,raw,human):(String,String,bool)=c.query_row(
        "SELECT m.sender_member_id,m.content,s.kind='user' FROM messages m
          JOIN members s ON s.id=m.sender_member_id AND s.group_id=m.group_id
          WHERE m.group_id=?1 AND m.id=?2 AND m.status='completed' AND s.roster_hidden=0 AND s.is_active=1
            AND NOT EXISTS(SELECT 1 FROM run_events e WHERE e.run_id=m.parent_run_id AND e.kind='review_decision')",
        params![group,id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).optional()?.ok_or_else(||Invalid("引用消息已不可用，请重新选择。".into()))?;
    let text = crate::message_content::extract_channel_text(&raw, "final");
    let visible = if human {
        text
    } else {
        super::handoff::visible_text(&text)
    };
    let payload = serde_json::to_vec(&(sender, visible)).map_err(|e| Storage(e.to_string()))?;
    Ok(Some(format!("{:x}", Sha256::digest(payload))))
}

fn targets(c: &Connection, g: &Group, mentions: &[String]) -> Result<Vec<String>, SendError> {
    let active: bool = c.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM json_each(?2) ids
           WHERE NOT EXISTS(SELECT 1 FROM members m WHERE m.id=ids.value AND m.group_id=?1
             AND m.is_active=1 AND m.roster_hidden=0
             AND NOT EXISTS(SELECT 1 FROM app_settings WHERE key='member.retiring.'||m.id)))",
        params![g.id, serde_json::json!(mentions).to_string()],
        |r| r.get(0),
    )?;
    if !active {
        return Err(Invalid("提及的成员已不可用，请重新选择。".into()));
    }
    let ids = db::resolve_target_agent_ids(c, &g.id, g.admin_member_id.as_deref(), mentions)
        .map_err(SendError::target)?;
    if ids.is_empty() {
        return Err(Invalid("没有可执行需求的 Agent。".into()));
    }
    for id in &ids {
        if !super::rules::available(c, &g.id, id).map_err(Storage)? {
            return Err(Invalid("执行者已不可用，请重新选择。".into()));
        }
    }
    Ok(ids)
}

pub(crate) fn list(
    c: &Connection,
    group: &str,
    user: Option<&str>,
) -> Result<Vec<Waiting>, SendError> {
    let inbox = Inbox::open(c, group, user.unwrap_or("seed-user-root"))?;
    Ok(inbox.entries.into_iter().map(|e| e.request).collect())
}

pub(crate) fn save(
    c: &mut Connection,
    group: &str,
    user: Option<&str>,
    input: Input,
) -> Result<Waiting, SendError> {
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let actor = user.unwrap_or("seed-user-root");
    let mut inbox = Inbox::open(&tx, group, actor)?;
    if inbox.member != input.sender_member_id {
        return Err(Denied("只能以本人成员身份暂存需求。".into()));
    }
    let g = project(&tx, group)?;
    dispatch::reject_retired_command(&input.content)?;
    if workflow::versions::current(&tx, group)
        .map_err(Invalid)?
        .is_some()
    {
        return Err(Invalid("项目已有活动版本，请直接发送需求。".into()));
    }
    let source = workflow::inheritance::latest(&tx, group)
        .map_err(Storage)?
        .ok_or_else(|| Invalid("项目尚无已发布版本，暂时不能保存待发需求。".into()))?;
    let quote_fingerprint = quote_fingerprint(&tx, group, &input.content)?;
    let target_member_ids = targets(&tx, &g, &input.mention_member_ids)?;
    for target in &target_member_ids {
        crate::agents::availability::preflight(&tx, target, user.is_some())
            .map_err(SendError::target)?;
    }
    let manager_generation = if input.mention_member_ids.is_empty() {
        Some(workflow::approval::generation(&tx, group).map_err(Storage)?)
    } else {
        None
    };
    if let Some(saved) = inbox.entries.iter().find(|e| {
        e.request.content == input.content
            && e.request.mention_member_ids == input.mention_member_ids
            && e.request.target_member_ids == target_member_ids
            && e.source == source
            && e.quote_fingerprint == quote_fingerprint
            && e.manager_generation == manager_generation
    }) {
        return Ok(saved.request.clone());
    }
    // A pre-existing read-only version is not a newly created version.
    // Keep a stable ID across database compaction and compare order on send.
    let last_version_id = tx.query_row(
        "SELECT id FROM project_versions WHERE group_id=?1 ORDER BY rowid DESC LIMIT 1",
        [group],
        |r| r.get(0),
    )?;
    let request = Waiting {
        id: db::id(),
        group_id: group.into(),
        sender_member_id: input.sender_member_id,
        content: input.content,
        mention_member_ids: input.mention_member_ids,
        target_member_ids,
        created_at: db::now(),
    };
    inbox.entries.push(Saved {
        request: request.clone(),
        author: actor.into(),
        source,
        last_version_id,
        quote_fingerprint,
        manager_generation,
    });
    inbox.persist(&tx)?;
    tx.commit()?;
    Ok(request)
}

pub(crate) fn remove(
    c: &mut Connection,
    group: &str,
    user: Option<&str>,
    id: &str,
) -> Result<(), SendError> {
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut inbox = Inbox::open(&tx, group, user.unwrap_or("seed-user-root"))?;
    if db::group_archived(&tx, group).map_err(Storage)? {
        return Err(Denied(db::ARCHIVED_WORK.into()));
    }
    inbox.take(id)?;
    inbox.persist(&tx)?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn send(
    c: &mut Connection,
    group: &str,
    user: Option<&str>,
    id: &str,
    version: &str,
) -> Result<Dispatch, SendError> {
    let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut inbox = Inbox::open(&tx, group, user.unwrap_or("seed-user-root"))?;
    let saved = inbox.take(id)?;
    let g = project(&tx, group)?;
    dispatch::reject_retired_command(&saved.request.content)?;
    // Check the group first. A guessed foreign ID must not disclose whether
    // that version exists or has already shipped.
    let fresh: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM project_versions src
          JOIN project_versions dst ON dst.group_id=src.group_id
          JOIN project_versions prev ON prev.group_id=src.group_id
          WHERE src.group_id=?1 AND src.id=?2 AND src.status='released' AND src.released_at IS NOT NULL
            AND dst.id=?3 AND prev.id=?4 AND dst.rowid>prev.rowid)",
        params![group, saved.source, version, saved.last_version_id],
        |r| r.get(0),
    )?;
    if !fresh {
        return Err(Invalid("请先选择本群新建的当前版本。".into()));
    }
    let current = workflow::versions::require_current(&tx, version).map_err(Invalid)?;
    if !matches!(
        current.status.as_str(),
        "planning" | "ready" | "wave_running" | "awaiting_acceptance"
    ) {
        return Err(Invalid(
            "目标版本已变化或暂时无法接收需求，请重新核对。".into(),
        ));
    }
    if release_drain::is_enabled(&tx).map_err(Storage)? {
        return Err(Invalid("服务正在排空任务，请稍后确认发送。".into()));
    }
    let request = saved.request;
    if quote_fingerprint(&tx, group, &request.content)? != saved.quote_fingerprint
        || targets(&tx, &g, &request.mention_member_ids)? != request.target_member_ids
        || (request.mention_member_ids.is_empty()
            && saved.manager_generation
                != Some(workflow::approval::generation(&tx, group).map_err(Storage)?))
    {
        return Err(Invalid("引用或执行者已变化，请重新核对后发送。".into()));
    }
    let sent = dispatch::send_in_tx(
        crate::agents::availability::preflight,
        &tx,
        group,
        &inbox.member,
        request.content,
        &request.mention_member_ids,
        user,
    )?;
    if sent.drain_active
        || sent.slash_reply_id.is_some()
        || sent.result.run_ids.len() != request.target_member_ids.len()
    {
        return Err(Invalid("当前暂时不能完整派发这条需求，请稍后重试。".into()));
    }
    inbox.persist(&tx)?;
    tx.commit()?;
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, release_drain};
    use std::sync::{Arc, Barrier};
    use SendError::{Denied, Invalid, Missing, Storage};

    fn fixture() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let c = db::open_db(file.path()).unwrap();
        c.execute_batch(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES
                  ('u','visitor','',1,0),('admin','other-admin','',1,1);
             INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES
                  ('g','Main','shared','root','a',1),('x','Another','shared','outside',NULL,1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
                  ('root','g','user','Owner','','',1,'seed-user-root'),
                  ('guest','g','user','Visitor','','',2,'u'),
                  ('a','g','agent','Manager','','',3,NULL),
                  ('b','g','agent','Builder','','',4,NULL),
                  ('outside','x','user','Visitor','','',5,'u'),
                  ('other','x','agent','Other','','',6,NULL);
             INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES
                  ('a','mock','ready',1),('b','mock','ready',1);
             INSERT INTO messages VALUES
                  ('q','g','a',NULL,'original quote','completed',1),
                  ('qx','x','other',NULL,'cross-group quote','completed',1);
             INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at,released_at) VALUES
                  ('v1','g','V1','draft','released',1,2,2);"
        ).unwrap();
        (file, c)
    }

    fn next(c: &Connection) {
        c.execute_batch(
            "INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at)
             VALUES ('v2','g','V2','draft','planning',3,3);",
        )
        .unwrap()
    }

    const GUEST: Option<&str> = Some("u");

    fn request(ids: &[&str]) -> Input {
        Input {
            sender_member_id: "guest".into(),
            content: "[引用消息 q]\n  deliver  ".into(),
            mention_member_ids: ids.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn unsent(c: &Connection) {
        unsent_with_transfers(c, 0);
    }

    fn unsent_with_transfers(c: &Connection, expected: i64) {
        let cards = crate::groups::admin::transfer::cards(c, "g").unwrap();
        assert_eq!(cards.len() as i64, expected);
        let counts:(i64,i64,i64,i64)=c.query_row(
            "SELECT (SELECT count(*) FROM messages WHERE group_id='g'), (SELECT count(*) FROM mentions),
                    (SELECT count(*) FROM task_runs WHERE group_id='g'), (SELECT count(*) FROM run_events)",
            [],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
        assert_eq!(counts, (1 + expected, 0, 0, 0));
    }

    #[test]
    fn availability_gate_rechecks_private_request_on_publish_and_retains_draft() {
        let (_file, mut c) = fixture();
        let first = save(&mut c, "g", GUEST, request(&["b", "a"])).unwrap();
        c.execute(
            "UPDATE agent_profiles SET runtime_status='unavailable' WHERE member_id='a'",
            [],
        )
        .unwrap();
        assert!(
            matches!(save(&mut c,"g",GUEST,request(&[])),Err(Invalid(e)) if e==db::UNAVAILABLE)
        );
        next(&c);
        assert!(
            matches!(send(&mut c,"g",GUEST,&first.id,"v2"),Err(Invalid(e)) if e==db::UNAVAILABLE)
        );
        unsent(&c);
        assert_eq!(list(&c, "g", GUEST).unwrap()[0].id, first.id);
    }

    #[test]
    fn retired_command_is_rejected_before_saving_or_checking_version_availability() {
        let (_file, mut c) = fixture();
        let mut input = request(&["b"]);
        input.content = "/market".into();
        let result = save(&mut c, "g", GUEST, input.clone());
        assert!(matches!(result, Err(Invalid(reason)) if reason == "该命令已停用。"));
        next(&c);
        input.content = "[引用消息 q]\n/market plan".into();
        let result = save(&mut c, "g", GUEST, input);
        assert!(matches!(result, Err(Invalid(reason)) if reason == "该命令已停用。"));
        assert!(list(&c, "g", GUEST).unwrap().is_empty());
        unsent(&c);
    }

    #[test]
    fn retired_command_in_a_legacy_draft_is_not_consumed_after_restart() {
        let (file, mut c) = fixture();
        let saved = save(&mut c, "g", GUEST, request(&["b"])).unwrap();
        let mut legacy = Inbox::open(&c, "g", "u").unwrap();
        legacy.entries[0].request.content = "[引用消息 q]\r\n /market --draft".into();
        legacy.persist(&c).unwrap();
        let before = db::get_setting_str(&c, &key("guest")).unwrap().unwrap();
        next(&c);
        drop(c);
        let mut c = db::open_db(file.path()).unwrap();
        let result = send(&mut c, "g", GUEST, &saved.id, "v2");
        assert!(matches!(result, Err(Invalid(reason)) if reason == "该命令已停用。"));
        assert_eq!(
            db::get_setting_str(&c, &key("guest")).unwrap().as_deref(),
            Some(before.as_str())
        );
        unsent(&c);
    }

    #[test]
    fn requests_survive_restart_and_send_the_exact_ordered_original_once() {
        let (file, mut c) = fixture();
        let input = request(&["b", "root", "a", "b"]);
        let first = save(&mut c, "g", GUEST, input.clone()).unwrap();
        assert_eq!(
            first.id,
            save(&mut c, "g", GUEST, input.clone()).unwrap().id
        );
        assert_eq!(first.target_member_ids, ["b", "a"]);
        assert_eq!(first.mention_member_ids, ["b", "root", "a", "b"]);
        assert!(matches!(
            send(&mut c, "g", GUEST, &first.id, "v1"),
            Err(Invalid(_))
        ));
        next(&c);
        drop(c);
        let mut c = db::open_db(file.path()).unwrap();
        let draft = list(&c, "g", GUEST).unwrap().pop().unwrap();
        assert_eq!(draft.id, first.id);
        assert_eq!(draft.content, input.content);
        assert!(matches!(
            send(&mut c, "g", GUEST, &draft.id, "v1"),
            Err(Invalid(_))
        ));
        unsent(&c);
        let result = send(&mut c, "g", GUEST, &draft.id, "v2").unwrap().result;
        assert_eq!(result.message.content, input.content);
        assert_eq!(result.run_ids.len(), 2);
        let runs: Vec<String> = c
            .prepare(
                "SELECT t.agent_member_id FROM task_runs t JOIN run_events e ON e.run_id=t.id
             WHERE t.root_message_id=?1 AND e.kind='version_binding'
             AND CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.versionId') END='v2'
             ORDER BY t.rowid",
            )
            .unwrap()
            .query_map([result.message.id], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(runs, ["b", "a"]);
        assert!(list(&c, "g", GUEST).unwrap().is_empty());
        assert!(matches!(
            send(&mut c, "g", GUEST, &first.id, "v2"),
            Err(Missing(_))
        ));
    }

    #[test]
    fn even_admins_need_their_own_active_identity_and_removal_forgets_the_private_copy() {
        let (_file, mut c) = fixture();
        assert!(matches!(
            save(&mut c, "g", None, request(&[])),
            Err(Denied(_))
        ));
        assert!(matches!(
            save(&mut c, "g", Some("seed-user-root"), request(&[])),
            Err(Denied(_))
        ));
        assert!(matches!(list(&c, "g", Some("admin")), Err(Denied(_))));
        let saved = save(&mut c, "g", GUEST, request(&[])).unwrap();
        assert!(list(&c, "g", None).unwrap().is_empty());
        assert!(list(&c, "x", GUEST).unwrap().is_empty());
        assert!(matches!(
            remove(&mut c, "g", None, &saved.id),
            Err(Missing(_))
        ));
        assert!(matches!(
            send(&mut c, "g", None, &saved.id, "v2"),
            Err(Missing(_))
        ));
        assert!(matches!(
            remove(&mut c, "x", GUEST, &saved.id),
            Err(Missing(_))
        ));
        let tx = c.transaction().unwrap();
        crate::groups::admin::deactivate(&tx, "g", "guest").unwrap();
        tx.commit().unwrap();
        assert!(matches!(list(&c, "g", GUEST), Err(Denied(_))));
        c.execute("UPDATE members SET is_active=1 WHERE id='guest'", [])
            .unwrap();
        assert!(list(&c, "g", GUEST).unwrap().is_empty());
        unsent(&c);
    }

    #[test]
    fn only_post_release_project_work_can_be_saved_and_a_desktop_user_can_discard_it() {
        let (_file, mut c) = fixture();
        for text in [
            "",
            " /board",
            "/approve",
            "[引用消息 q]\n /board",
            "[引用消息 qx]\nno",
            "[引用消息 missing]\nno",
            "[引用消息 q]\n  ",
        ] {
            let mut input = request(&[]);
            input.content = text.into();
            assert!(
                matches!(save(&mut c, "g", GUEST, input), Err(Invalid(_))),
                "{text}"
            );
        }
        for ids in [
            &["root"][..],
            &["a", "other"],
            &["missing"],
            &["a", "missing"],
        ] {
            assert!(matches!(
                save(&mut c, "g", GUEST, request(ids)),
                Err(Invalid(_))
            ));
        }
        let mut input = request(&[]);
        input.sender_member_id = "root".into();
        let id = save(&mut c, "g", None, input).unwrap().id;
        remove(&mut c, "g", Some("seed-user-root"), &id).unwrap();
        assert!(list(&c, "g", None).unwrap().is_empty());
        for sql in [
            "UPDATE groups SET group_kind='chat' WHERE id='g'",
            "UPDATE groups SET group_kind='project',is_system=1 WHERE id='g'",
            "UPDATE groups SET is_system=0,archived=1 WHERE id='g'",
            "UPDATE groups SET archived=0 WHERE id='g'; DELETE FROM project_versions WHERE id='v1'",
        ] {
            c.execute_batch(sql).unwrap();
            assert!(
                matches!(save(&mut c, "g", GUEST, request(&[])), Err(Invalid(_))),
                "{sql}"
            );
        }
        next(&c);
        assert!(matches!(
            save(&mut c, "g", GUEST, request(&[])),
            Err(Invalid(_))
        ));
        unsent(&c);
    }

    #[test]
    fn stale_reference_or_recipient_cannot_silently_fall_back_or_shrink_the_queue() {
        let (_file, mut c) = fixture();
        let explicit = save(&mut c, "g", GUEST, request(&["b", "a"])).unwrap().id;
        let implicit = save(&mut c, "g", GUEST, request(&[])).unwrap().id;
        next(&c);
        for sql in [
            "UPDATE members SET is_active=0 WHERE id='b'",
            "UPDATE members SET is_active=1 WHERE id='b';UPDATE messages SET status='failed' WHERE id='q'",
            "UPDATE messages SET status='completed',content='replaced quote' WHERE id='q'",
            "UPDATE messages SET content='original quote' WHERE id='q';UPDATE groups SET archived=1 WHERE id='g'",
            "UPDATE groups SET archived=0 WHERE id='g';UPDATE project_versions SET status='released' WHERE id='v2'",
            "UPDATE project_versions SET status='planning' WHERE id='v2';UPDATE project_versions SET status='planning',released_at=NULL WHERE id='v1'",
        ]{
            c.execute_batch(sql).unwrap();
            assert!(matches!(send(&mut c,"g",GUEST,&explicit,"v2"),Err(Invalid(_))),"{sql}");
            unsent(&c);
        }
        c.execute(
            "UPDATE project_versions SET status='released',released_at=2 WHERE id='v1'",
            [],
        )
        .unwrap();
        // Only CLI members can take the manager role. The original draft
        // must now be rejected by its recipient and generation check.
        c.execute("UPDATE agent_profiles SET adapter='codex'", [])
            .unwrap();
        crate::groups::admin::set(&c, "g", Some("b")).unwrap();
        assert!(matches!(
            send(&mut c, "g", GUEST, &implicit, "v2"),
            Err(Invalid(message)) if message.contains("执行者已变化")
        ));
        crate::groups::admin::set(&c, "g", Some("a")).unwrap();
        assert!(matches!(
            send(&mut c, "g", GUEST, &implicit, "v2"),
            Err(Invalid(message)) if message.contains("执行者已变化")
        ));
        assert_eq!(list(&c, "g", GUEST).unwrap().len(), 2);
        // Only the two administrative messages were published. Both
        // user requests are still private, with no mentions or runs.
        unsent_with_transfers(&c, 2);
    }

    #[test]
    fn ask_drain_or_late_storage_failure_roll_back_the_entire_dispatch_and_keep_the_request() {
        let (_file, mut c) = fixture();
        let saved = save(&mut c, "g", GUEST, request(&[])).unwrap().id;
        next(&c);
        release_drain::set_enabled(&c, true).unwrap();
        assert!(matches!(
            send(&mut c, "g", GUEST, &saved, "v2"),
            Err(Invalid(_))
        ));
        release_drain::set_enabled(&c, false).unwrap();
        c.execute(
            "UPDATE project_versions SET status='asking',requester_member_id='root' WHERE id='v2'",
            [],
        )
        .unwrap();
        assert!(matches!(
            send(&mut c, "g", GUEST, &saved, "v2"),
            Err(Invalid(_))
        ));
        c.execute_batch(
            "UPDATE project_versions SET status='planning' WHERE id='v2';
             CREATE TRIGGER fail_at_end BEFORE DELETE ON app_settings WHEN OLD.key LIKE 'waiting.requests.%'
            BEGIN SELECT RAISE(ABORT,'forced'); END;",
        )
        .unwrap();
        assert!(matches!(
            send(&mut c, "g", GUEST, &saved, "v2"),
            Err(Storage(_))
        ));
        unsent(&c);
        assert_eq!(list(&c, "g", GUEST).unwrap()[0].id, saved);
        c.execute_batch("DROP TRIGGER fail_at_end").unwrap();
        assert_eq!(
            send(&mut c, "g", GUEST, &saved, "v2")
                .unwrap()
                .result
                .run_ids
                .len(),
            1
        );
    }

    #[test]
    fn a_foreign_version_is_indistinguishable_from_a_missing_one() {
        let (_file, mut c) = fixture();
        let saved = save(&mut c, "g", GUEST, request(&[])).unwrap();
        next(&c);
        c.execute_batch("INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at,released_at)
                           VALUES ('foreign','x','Other','draft','released',1,2,2);").unwrap();
        let mut invalid = |version| {
            let Err(Invalid(message)) = send(&mut c, "g", GUEST, &saved.id, version) else {
                panic!("unexpected result for {version}")
            };
            message
        };
        assert_eq!(invalid("foreign"), invalid("missing"));
        unsent(&c);
        assert_eq!(list(&c, "g", GUEST).unwrap()[0].id, saved.id);
    }

    #[test]
    fn an_old_read_only_version_or_rebound_login_cannot_replay_the_saved_request() {
        let (_file, mut c) = fixture();
        next(&c);
        c.execute(
            "INSERT INTO app_settings(key,value) VALUES('version.readonly.v2','g')",
            [],
        )
        .unwrap();
        let id = save(&mut c, "g", GUEST, request(&[])).unwrap().id;
        c.execute(
            "DELETE FROM app_settings WHERE key='version.readonly.v2'",
            [],
        )
        .unwrap();
        assert!(matches!(
            send(&mut c, "g", GUEST, &id, "v2"),
            Err(Invalid(_))
        ));
        c.execute(
            "UPDATE members SET auth_user_id='admin' WHERE id='guest'",
            [],
        )
        .unwrap();
        assert!(list(&c, "g", Some("admin")).unwrap().is_empty());
        assert!(matches!(list(&c, "g", GUEST), Err(Denied(_))));
        assert!(matches!(
            send(&mut c, "g", Some("admin"), &id, "v2"),
            Err(Missing(_))
        ));
        db::hard_delete_member(&c, "g", "guest").unwrap();
        assert!(db::get_setting_str(&c, &key("guest")).unwrap().is_none());
        unsent(&c);
    }

    #[test]
    fn simultaneous_confirmations_have_only_one_commit_point() {
        let (file, mut c) = fixture();
        let saved = save(&mut c, "g", GUEST, request(&["a", "b"])).unwrap().id;
        next(&c);
        let barrier = Arc::new(Barrier::new(2));
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let gate = barrier.clone();
                let path = file.path().to_owned();
                let id = saved.clone();
                std::thread::spawn(move || {
                    let mut other = db::open_db(&path).unwrap();
                    gate.wait();
                    send(&mut other, "g", GUEST, &id, "v2")
                })
            })
            .collect();
        let results: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
        assert_eq!(
            results.iter().filter(|r| r.is_ok()).count(),
            1,
            "{results:?}"
        );
        assert_eq!(
            results
                .iter()
                .filter(|r| matches!(r, Err(Missing(_))))
                .count(),
            1
        );
        assert_eq!(db::get_runs(&c, "g").unwrap().len(), 2);
        assert_eq!(db::get_messages_recent(&c, "g", 20).unwrap().len(), 2);
    }
}
