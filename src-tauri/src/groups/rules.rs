//! Project rules and the policy snapshot for an individual execution.
use crate::{
    db::{self, AppResult},
    models::TaskRun,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Default, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuleConfig {
    pub group_id: String,
    pub announcement: String,
    pub review_rules: Vec<ReviewRule>,
    pub conflict_keywords: Vec<String>,
}

#[derive(Default, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewRule {
    pub mode: String,
    pub agent_member_id: Option<String>,
    pub keyword: Option<String>,
    pub reviewer_member_id: String,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Review {
    None,
    Agent(String),
    Human(String),
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Structured {
    review_rules: Vec<ReviewRule>,
    conflict_keywords: Vec<String>,
}

fn key(group: &str) -> String {
    format!("project_rules:{group}")
}

// Read both halves at one SQLite revision, even outside the claim transaction.
pub(crate) fn read(conn: &Connection, group: &str) -> AppResult<RuleConfig> {
    super::guide_access::require_visible(conn, group)?;
    let (announcement, raw): (String, Option<String>) = conn
        .query_row(
            "SELECT COALESCE(g.announcement,''), s.value FROM groups g
         LEFT JOIN app_settings s ON s.key=?2 WHERE g.id=?1",
            params![group, key(group)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("找不到群聊。")?;
    let fields: Structured = raw
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|e| format!("群规则读取失败：{e}"))?
        .unwrap_or_default();
    Ok(RuleConfig {
        group_id: group.to_owned(),
        announcement,
        review_rules: fields.review_rules,
        conflict_keywords: fields.conflict_keywords,
    })
}

pub(crate) fn creator(conn: &Connection, group: &str, user: Option<&str>) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM groups g JOIN members m
           ON m.group_id=g.id AND m.id=g.owner_member_id
         WHERE g.id=?1 AND m.kind='user' AND m.is_active=1 AND m.roster_hidden=0
           AND m.auth_user_id=?2 AND ?2<>'')",
        params![group, user.unwrap_or("seed-user-root")],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn assignable(conn: &Connection, group: &str, id: &str) -> AppResult<bool> {
    if super::retirement::pending(conn, id)? {
        return Ok(false);
    }
    Ok(available(conn, group, id)? && can_receive(conn, id)?)
}

/// A missing executor is an expected reason to hand a new assignment back to
/// a human. Propagate storage failures instead of publishing partial results.
pub(crate) fn can_receive(conn: &Connection, id: &str) -> AppResult<bool> {
    match db::require_available_executor(conn, id) {
        Ok(()) => Ok(true),
        Err(reason) if reason == db::UNAVAILABLE || reason == crate::adapters::RETIRED => Ok(false),
        Err(reason) => Err(reason),
    }
}

pub(crate) fn available(conn: &Connection, group: &str, id: &str) -> AppResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM members m LEFT JOIN agent_profiles p ON p.member_id=m.id
         WHERE m.group_id=?1 AND m.id=?2 AND m.kind IN ('agent','chatbot')
           AND m.is_active=1 AND m.roster_hidden=0 AND COALESCE(p.system_locked,0)=0)",
        params![group, id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

fn validate(conn: &Connection, fields: &mut Structured, group: &str) -> AppResult<()> {
    let mut triggers = HashSet::new();
    for rule in &mut fields.review_rules {
        let trigger = match (
            rule.mode.as_str(),
            rule.agent_member_id.as_deref(),
            rule.keyword.as_mut(),
        ) {
            ("all", None, None) => String::new(),
            ("agent", Some(id), None) if assignable(conn, group, id)? => id.to_owned(),
            ("keyword", None, Some(word)) if !word.trim().is_empty() => {
                *word = word.trim().to_string();
                word.to_lowercase()
            }
            _ => return Err("请填写有效的审查条件，执行者必须是本群可用的 Agent。".into()),
        };
        if !triggers.insert((&rule.mode, trigger)) {
            return Err("不能重复设置相同的审查条件。".into());
        }
        if !assignable(conn, group, &rule.reviewer_member_id)? {
            return Err("请选择本群可用的审查人。".into());
        }
    }
    let mut seen = HashSet::new();
    for word in &mut fields.conflict_keywords {
        *word = word.trim().to_string();
        if word.is_empty() || !seen.insert(word.to_lowercase()) {
            return Err("冲突关键词不能为空或重复。".into());
        }
    }
    Ok(())
}

// Never leave a structured change behind when the announcement is refused.
pub(crate) fn save(conn: &Connection, user: Option<&str>, config: &RuleConfig) -> AppResult<()> {
    db::edit_group_config(conn, || save_in_tx(conn, user, config))
}

fn save_in_tx(conn: &Connection, user: Option<&str>, config: &RuleConfig) -> AppResult<()> {
    let group = &config.group_id;
    super::guide_access::require_mutable(conn, group)?;
    if !creator(conn, group, user)? {
        return Err("仅群创建者可以修改群规则。".into());
    }
    db::require_config_writable(conn, group)?;
    let old = read(conn, group)?;
    // A removed reviewer cannot block an announcement edit. Keep the rule
    // intact so execution still requires independent human review.
    if config.review_rules != old.review_rules || config.conflict_keywords != old.conflict_keywords
    {
        if db::get_group(conn, group)?.group_kind != "project" {
            return Err("仅项目群支持结构化规则。".into());
        }
        let mut fields = Structured {
            review_rules: config.review_rules.clone(),
            conflict_keywords: config.conflict_keywords.clone(),
        };
        validate(conn, &mut fields, group)?;
        db::set_setting_str(
            conn,
            &key(group),
            &serde_json::to_string(&fields).map_err(|e| e.to_string())?,
        )?;
    }
    db::set_group_announcement(conn, group, config.announcement.trim())?;
    Ok(())
}

pub(crate) fn conflicts(config: &RuleConfig, instruction: &str) -> Vec<String> {
    let text = instruction.to_lowercase();
    config
        .conflict_keywords
        .iter()
        .filter(|word| !word.is_empty() && text.contains(&word.to_lowercase()))
        .cloned()
        .collect()
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    config: RuleConfig,
    agent_member_id: String,
    root_message_id: String,
    output_message_id: Option<String>,
    reviewer_member_id: Option<String>,
}

// Resolve the first match against the actual instruction while claiming the
// run. Do not persist the instruction a second time or inspect assistant text.
pub(crate) fn capture(
    conn: &Connection,
    run: &TaskRun,
    config: &RuleConfig,
    instruction: &str,
) -> AppResult<()> {
    if config.group_id != run.group_id {
        return Err("任务和群规则不属于同一群。".into());
    }
    let (output, eligible): (Option<String>, bool) = conn.query_row(
        "SELECT t.output_message_id, EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind IN ('user_dispatch','delegated','goal_round'))
            AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind IN ('review_request','delegation_summary'))
         FROM task_runs t WHERE t.id=?1 AND t.group_id=?2 AND t.agent_member_id=?3 AND t.root_message_id=?4",
        params![run.id,run.group_id,run.agent_member_id,run.root_message_id],|r| Ok((r.get(0)?,r.get(1)?))
    ).map_err(|e|e.to_string())?;
    if run.output_message_id.is_some() && run.output_message_id != output {
        return Err("任务的执行轮次已变化。".into());
    }
    // Capture may precede output assignment. A second capture for the same
    // output must never replace its policy, even after interruption.
    if output.is_some()
        && latest(conn, run)?.is_some_and(|previous| {
            previous.output_message_id.is_none() || previous.output_message_id == output
        })
    {
        return Ok(());
    }
    let input = instruction.to_lowercase();
    let matched = config
        .review_rules
        .iter()
        .find(|rule| match rule.mode.as_str() {
            "all" => true,
            "agent" => rule.agent_member_id.as_ref() == Some(&run.agent_member_id),
            "keyword" => rule
                .keyword
                .as_ref()
                .is_some_and(|word| input.contains(&word.to_lowercase())),
            _ => false,
        });
    let snapshot = Snapshot {
        config: config.clone(),
        agent_member_id: run.agent_member_id.clone(),
        root_message_id: run.root_message_id.clone(),
        output_message_id: output,
        reviewer_member_id: matched
            .filter(|_| eligible)
            .map(|rule| rule.reviewer_member_id.clone()),
    };
    db::insert_run_event(
        conn,
        &run.id,
        "rule_snapshot",
        &serde_json::to_string(&snapshot).map_err(|e| e.to_string())?,
    )
}

fn latest(conn: &Connection, run: &TaskRun) -> AppResult<Option<Snapshot>> {
    let row: Option<(String, bool)> = conn
        .query_row(
            "SELECT e.payload, t.output_message_id IS ?2
         FROM run_events e JOIN task_runs t ON t.id=e.run_id
         WHERE e.run_id=?1 AND e.kind='rule_snapshot' ORDER BY e.seq DESC LIMIT 1",
            params![run.id, run.output_message_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((raw, current)) = row else {
        return Ok(None);
    };
    if !current {
        return Err("任务的执行轮次已变化。".into());
    }
    let snap: Snapshot =
        serde_json::from_str(&raw).map_err(|e| format!("任务规则读取失败：{e}"))?;
    if snap.config.group_id != run.group_id
        || snap.agent_member_id != run.agent_member_id
        || snap.root_message_id != run.root_message_id
    {
        return Err("任务与规则快照不匹配。".into());
    }
    Ok(Some(snap))
}

fn snapshot(conn: &Connection, run: &TaskRun) -> AppResult<Option<Snapshot>> {
    let snap = latest(conn, run)?;
    if snap.as_ref().is_some_and(|s| {
        s.output_message_id.is_some() && s.output_message_id != run.output_message_id
    }) {
        return Err("任务的执行轮次已变化。".into());
    }
    Ok(snap)
}

pub(crate) fn prompt(conn: &Connection, run: &TaskRun) -> AppResult<String> {
    let Some(snap) = snapshot(conn, run)? else {
        return Ok(db::get_group(conn, &run.group_id)?.announcement);
    };
    let config = snap.config;
    if config.review_rules.is_empty() && config.conflict_keywords.is_empty() {
        return Ok(config.announcement);
    }
    let mut lines = vec!["【结构化群规则，优先于自然语言规则】".into()];
    if !config.conflict_keywords.is_empty() {
        lines.push(format!(
            "冲突关键词（面板在执行前检查）：{:?}",
            config.conflict_keywords
        ));
    }
    if !config.review_rules.is_empty() {
        lines.push("自动审查由面板执行，按下列顺序采用首条匹配的规则：".into());
        for rule in config.review_rules {
            let condition = match (rule.agent_member_id, rule.keyword) {
                (Some(id), _) => format!("执行者 ID 为 {id}"),
                (_, Some(word)) => format!("指令包含 {word:?}"),
                _ => "所有任务".to_string(),
            };
            lines.push(format!(
                "{condition} → 审查人 ID 为 {}",
                rule.reviewer_member_id
            ));
        }
    }
    if !config.announcement.trim().is_empty() {
        lines.push(format!("【自然语言规则】\n{}", config.announcement));
    }
    Ok(lines.join("\n"))
}

/// Reviewers can leave the group while the review is waiting for a slot.
/// Keep the original output pending, with a visible reason for the user.
pub(crate) fn retire_unavailable_review(
    conn: &Connection,
    group: &str,
    id: &str,
) -> AppResult<bool> {
    let pair:Option<(String,String,String)>=conn.query_row(
        "SELECT p.id,p.agent_member_id,t.agent_member_id FROM task_runs t JOIN task_runs p
            ON t.parent_run_id=p.id AND t.root_message_id=p.output_message_id AND t.group_id=p.group_id
         WHERE t.group_id=?1 AND t.id=?2 AND t.status='queued'
           AND p.review_status='pending' AND p.reviewer_member_id=t.agent_member_id
           AND EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind='review_request')",
        params![group,id], |r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))
    ).optional().map_err(|e|e.to_string())?;
    let Some((parent, executor, reviewer)) = pair else {
        return Ok(false);
    };
    let Review::Human(reason) = assign(conn, group, &executor, reviewer)? else {
        return Ok(false);
    };
    // Losing a reviewer is not a cancellation of their parent's work. A
    // generic cancellation would also reject an isolated collaboration.
    let cancelled = conn
        .execute(
            "UPDATE task_runs SET status='cancelled',completed_at=?2 WHERE id=?1
          AND status='queued' AND output_message_id IS NULL AND parent_run_id=?3",
            params![id, db::now(), parent],
        )
        .map_err(|e| e.to_string())?;
    if cancelled != 1 {
        return Err("审查状态已变化。".into());
    }
    super::review_context::release(conn, id)?;
    db::insert_run_event(conn, id, "cancelled", "{}")?;
    let handed_back = conn
        .execute(
            "UPDATE task_runs SET reviewer_member_id=NULL,error_message=?2 WHERE id=?1
          AND status='awaiting_review' AND review_status='pending'",
            params![parent, reason],
        )
        .map_err(|e| e.to_string())?;
    if handed_back != 1 {
        return Err("未能转交人工审查。".into());
    }
    db::insert_run_event(
        conn,
        &parent,
        "awaiting_review",
        &serde_json::json!({"manual":true,"reason":reason}).to_string(),
    )?;
    Ok(true)
}

pub(crate) fn review(conn: &Connection, run: &TaskRun) -> AppResult<Review> {
    let id = if let Some(id) = snapshot(conn, run)?.and_then(|snap| snap.reviewer_member_id) {
        id
    } else if let Some(previous) = super::rework::context(conn, run)? {
        previous.reviewer_id
    } else {
        return Ok(Review::None);
    };
    assign(conn, &run.group_id, &run.agent_member_id, id)
}

fn assign(conn: &Connection, group: &str, executor: &str, id: String) -> AppResult<Review> {
    if id == executor {
        return Ok(Review::Human("审查人与执行者相同，需要人工审查。".into()));
    }
    if !assignable(conn, group, &id)? {
        return Ok(Review::Human("指定的审查人已不可用，需要人工审查。".into()));
    }
    Ok(Review::Agent(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn fixture() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,announcement) VALUES
                ('g','G','shared','u',1,'before'),('x','X','shared','v',1,'other');
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
                ('u','g','user','Owner','','',1,'seed-user-root'),('v','x','user','Other','','',1,'owner-x'),
                ('root','x','user','Administrator','','',1,'seed-user-root'),
                ('a','g','agent','A','','',1,NULL),('b','g','agent','B','','',1,NULL),
                ('c','g','chatbot','C','','',1,NULL),('f','x','agent','Foreign','','',1,NULL),
                ('locked','g','agent','Bootstrap','','',1,NULL);
             INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at,system_locked)
                VALUES('locked','dsh','ready',1,1);
             INSERT INTO messages VALUES ('m','g','u',NULL,'original','completed',1);"
        ).unwrap();
        (file, conn)
    }

    fn rule(mode: &str, criterion: &str, reviewer: &str) -> ReviewRule {
        ReviewRule {
            mode: mode.into(),
            agent_member_id: (mode == "agent").then(|| criterion.to_string()),
            keyword: (mode == "keyword").then(|| criterion.to_string()),
            reviewer_member_id: reviewer.into(),
        }
    }

    fn config(group: &str) -> RuleConfig {
        RuleConfig {
            group_id: group.into(),
            announcement: "自然语言规则".into(),
            review_rules: vec![
                rule("keyword", "HOTFIX", "c"),
                rule("agent", "a", "b"),
                rule("all", "", "a"),
            ],
            conflict_keywords: vec!["Deploy".into(), "上线".into()],
        }
    }

    fn create(conn: &Connection, agent: &str, kind: &str) -> TaskRun {
        let id = db::create_task_run(conn, "g", "m", agent, None, 0).unwrap();
        db::insert_run_event(conn, &id, kind, "{}").unwrap();
        conn.query_row(
            &format!("{} WHERE id=?1", db::RUN_SELECT),
            [id],
            db::run_from_row,
        )
        .unwrap()
    }

    #[test]
    fn archive_settings_block_legacy_and_structured_writes_without_partial_changes() {
        use crate::groups::rule_access::{self, Change};
        let (file, mut conn) = fixture();
        let before = read(&conn, "g").unwrap();
        assert!(rule_access::view(&conn, "g", None).unwrap().can_edit);
        // Another writer archived the group after the original preview.
        db::open_db(file.path())
            .unwrap()
            .execute("UPDATE groups SET archived=1 WHERE id='g'", [])
            .unwrap();
        assert!(save(&conn, None, &config("g")).is_err());
        assert!(rule_access::write(
            &mut conn,
            "g",
            Some("seed-user-root"),
            Change::Text("bad".into())
        )
        .is_err());
        assert!(db::set_group_announcement(&conn, "g", "bad").is_err());
        assert!(db::update_group_workspace(&conn, "g", "bad").is_err());
        assert_eq!(read(&conn, "g").unwrap(), before);
        assert_eq!(db::get_group(&conn, "g").unwrap().workspace_path, "shared");
        assert!(!rule_access::view(&conn, "g", None).unwrap().can_edit);
        assert!(creator(&conn, "g", None).unwrap());
        db::set_group_announcement(&conn, "x", "independent").unwrap();
        conn.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
            .unwrap();
        save(&conn, None, &config("g")).unwrap();
        assert_eq!(read(&conn, "g").unwrap(), config("g"));
    }

    #[test]
    fn archive_settings_roll_back_the_whole_rule_if_announcement_update_fails() {
        let (_file, c) = fixture();
        let before = read(&c, "g").unwrap();
        c.execute_batch(
            "CREATE TRIGGER prevent_incomplete_rule BEFORE UPDATE OF announcement ON groups
        BEGIN SELECT RAISE(ABORT,'not saved'); END;",
        )
        .unwrap();
        assert!(save(&c, None, &config("g")).is_err());
        assert_eq!(read(&c, "g").unwrap(), before);
        assert!(c.is_autocommit());
    }

    #[test]
    fn archive_settings_bind_each_profile_to_its_actual_group_and_preserve_sessions() {
        let (_file, c) = fixture();
        c.execute_batch("INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at,model,api_key,api_url,executable_path,workspace_path,cli_session_id)
             VALUES('a','mock','ready',1,'old','fixture','old','old','old','same'),('f','mock','ready',1,'old',NULL,NULL,NULL,NULL,NULL);
             UPDATE groups SET archived=1 WHERE id='g';").unwrap();
        for nested in [false, true] {
            let tx = nested.then(|| c.unchecked_transaction().unwrap());
            let conn: &Connection = tx.as_deref().unwrap_or(&c);
            for result in [
                db::set_member_model(conn, "a", Some("new")),
                db::set_member_api_url(conn, "a", None),
                db::set_member_api_key(conn, "a", None),
                db::set_member_workspace(conn, "a", "new"),
                db::set_member_executable(conn, "a", None),
            ] {
                assert!(result.unwrap_err().contains("归档"));
            }
            db::set_member_model(conn, "f", Some("new")).unwrap();
            assert_eq!(
                db::set_member_model(conn, "missing", None).unwrap_err(),
                "找不到 Agent 配置。"
            );
            if let Some(tx) = tx {
                tx.commit().unwrap();
            }
        }
        assert!(c.query_row("SELECT model='old' AND api_key='fixture' AND api_url='old' AND workspace_path='old'
        AND executable_path='old' AND cli_session_id='same' AND updated_at=1 FROM agent_profiles WHERE member_id='a'",[],|r|r.get::<_,bool>(0)).unwrap());
        c.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
            .unwrap();
        db::set_member_model(&c, "a", Some("restored")).unwrap();
    }

    #[test]
    fn creator_is_the_visible_bound_owner_even_for_admin_and_desktop() {
        let (_file, conn) = fixture();
        assert!(creator(&conn, "g", None).unwrap());
        assert!(creator(&conn, "x", Some("owner-x")).unwrap());
        for user in [None, Some("seed-user-root"), Some("stranger")] {
            assert!(!creator(&conn, "x", user).unwrap());
            assert!(save(&conn, user, &config("x")).is_err());
        }
        for sql in [
            "UPDATE members SET roster_hidden=1 WHERE id='u'",
            "UPDATE members SET roster_hidden=0,is_active=0 WHERE id='u'",
            "UPDATE members SET is_active=1,auth_user_id=NULL WHERE id='u'",
        ] {
            conn.execute(sql, []).unwrap();
            assert!(!creator(&conn, "g", None).unwrap());
            assert!(save(&conn, None, &config("g")).is_err());
        }
    }

    #[test]
    fn same_workspace_keeps_independent_rules_and_legacy_announcements() {
        let (file, conn) = fixture();
        let config = config("g");
        save(&conn, None, &config).unwrap();
        let other = read(&conn, "x").unwrap();
        assert_eq!(other.announcement, "other");
        assert!(other.review_rules.is_empty());
        conn.execute("UPDATE groups SET group_kind='chat' WHERE id='x'", [])
            .unwrap();
        let mut chat = other.clone();
        chat.announcement = "chat".into();
        save(&conn, Some("owner-x"), &chat).unwrap();
        chat.conflict_keywords.push("chat".into());
        assert!(save(&conn, Some("owner-x"), &chat).is_err());
        drop(conn);
        let reopened = db::open_db(file.path()).unwrap();
        assert_eq!(read(&reopened, "g").unwrap(), config);
        assert_eq!(
            db::get_group(&reopened, "g").unwrap().announcement,
            config.announcement
        );
        assert_eq!(read(&reopened, "x").unwrap().announcement, "chat");
        db::set_setting_str(&reopened, "desktop_guide_access", "project").unwrap();
        let guide = super::super::guide::GROUP;
        assert!(save(
            &reopened,
            None,
            &RuleConfig {
                group_id: guide.into(),
                ..Default::default()
            }
        )
        .is_err());
    }

    #[test]
    fn invalid_duplicate_or_unavailable_entries_never_change_the_announcement() {
        let (_file, conn) = fixture();
        for invalid in [
            rule("bad", "", "a"),
            rule("keyword", " ", "a"),
            rule("agent", "f", "b"),
            rule("all", "", "locked"),
            rule("all", "", "f"),
            rule("all", "", "u"),
            rule("all", "", ""),
            ReviewRule {
                keyword: Some("ambiguous".into()),
                ..rule("all", "", "b")
            },
        ] {
            let mut candidate = config("g");
            candidate.review_rules = vec![invalid];
            assert!(save(&conn, None, &candidate).is_err());
        }
        for invalid in [
            rule("keyword", "hotfix", "b"),
            rule("agent", "a", "c"),
            rule("all", "", "b"),
        ] {
            let mut candidate = config("g");
            candidate.review_rules.push(invalid);
            assert!(save(&conn, None, &candidate).is_err());
        }
        for invalid in ["  ", "deploy", " DEPLOY "] {
            let mut candidate = config("g");
            candidate.conflict_keywords.push(invalid.into());
            assert!(save(&conn, None, &candidate).is_err());
        }
        assert_eq!(read(&conn, "g").unwrap().announcement, "before");
    }

    #[test]
    fn structured_rules_are_pinned_at_start_and_review_uses_the_first_match() {
        let (file, conn) = fixture();
        let first = config("g");
        let queued = create(&conn, "a", "user_dispatch");
        assert_eq!(prompt(&conn, &queued).unwrap(), "before");
        assert_eq!(review(&conn, &queued).unwrap(), Review::None);
        save(&conn, None, &first).unwrap();
        let started = create(&conn, "a", "delegated");
        capture(&conn, &started, &first, "Please hotfix").unwrap();
        let by_agent = create(&conn, "a", "user_dispatch");
        capture(&conn, &by_agent, &first, "normal").unwrap();
        assert_eq!(review(&conn, &by_agent).unwrap(), Review::Agent("b".into()));
        let by_all = create(&conn, "b", "user_dispatch");
        capture(&conn, &by_all, &first, "normal").unwrap();
        assert_eq!(review(&conn, &by_all).unwrap(), Review::Agent("a".into()));
        let new = RuleConfig {
            group_id: "g".into(),
            announcement: "after".into(),
            ..Default::default()
        };
        save(&conn, None, &new).unwrap();
        capture(&conn, &queued, &new, "hotfix").unwrap();
        drop(conn);
        let conn = db::open_db(file.path()).unwrap();
        assert_eq!(prompt(&conn, &queued).unwrap(), "after");
        assert_eq!(review(&conn, &queued).unwrap(), Review::None);
        let text = prompt(&conn, &started).unwrap();
        assert!(text.find("结构化").unwrap() < text.find("自然语言规则").unwrap());
        assert!(text.contains("HOTFIX") && text.contains("Deploy"));
        assert!(!text.contains("after"));
        assert_eq!(review(&conn, &started).unwrap(), Review::Agent("c".into()));
        assert!(capture(&conn, &started, &config("x"), "").is_err());
        let mut wrong = started.clone();
        wrong.group_id = "x".into();
        assert!(prompt(&conn, &wrong).is_err());
        assert!(review(&conn, &wrong).is_err());
    }

    #[test]
    fn queued_claims_use_their_own_output_even_after_background_recovery() {
        let (_file, conn) = fixture();
        let mut cfg = config("g");
        for attempt in ["first", "second"] {
            let mut run = create(&conn, "a", "workflow");
            cfg.announcement = attempt.to_string();
            capture(&conn, &run, &cfg, "hotfix").unwrap();
            conn.execute(
                "UPDATE task_runs SET status='running',output_message_id=?1 WHERE id=?2",
                params![attempt, run.id],
            )
            .unwrap();
            run.output_message_id = Some(attempt.to_owned());
            assert!(prompt(&conn, &run).unwrap().contains(attempt));
            assert_eq!(review(&conn, &run).unwrap(), Review::None);
            super::super::queue_lifecycle::recover(&conn).unwrap();
            let saved = crate::groups::completion::run_by_id(&conn, &run.id).unwrap();
            assert_eq!(saved.status, "interrupted");
            assert_eq!(saved.output_message_id.as_deref(), Some(attempt));
            cfg.announcement = "changed later".into();
            capture(&conn, &saved, &cfg, "other").unwrap();
            let pinned = prompt(&conn, &saved).unwrap();
            assert!(pinned.contains(attempt));
            assert!(!pinned.contains("changed later"));
        }
    }

    #[test]
    fn duplicate_capture_cannot_replace_a_running_policy_and_recovery_is_fresh() {
        let (_file, conn) = fixture();
        let mut run = create(&conn, "a", "user_dispatch");
        let mut start = |id: &str| {
            conn.execute(
                "UPDATE task_runs SET status='running',output_message_id=?1 WHERE id=?2",
                params![id, run.id],
            )
            .unwrap();
            run.output_message_id = Some(id.to_string());
            run.clone()
        };
        let first = start("first");
        let config = config("g");
        let new = RuleConfig {
            group_id: "g".into(),
            announcement: "next attempt".into(),
            ..Default::default()
        };
        capture(&conn, &first, &config, "hotfix").unwrap();
        capture(&conn, &first, &new, "other").unwrap();
        assert_eq!(review(&conn, &first).unwrap(), Review::Agent("c".into()));
        // Historic rows may have reused the same run with a different output.
        let second = start("second");
        capture(&conn, &second, &new, "other").unwrap();
        assert_eq!(prompt(&conn, &second).unwrap(), "next attempt");
        assert_eq!(review(&conn, &second).unwrap(), Review::None);
        assert!(prompt(&conn, &first).is_err());
    }

    #[test]
    fn lost_or_self_reviewer_requires_human_without_falling_through() {
        let (_file, conn) = fixture();
        let mut config = config("g");
        save(&conn, None, &config).unwrap();
        let run = create(&conn, "a", "user_dispatch");
        capture(&conn, &run, &config, "normal").unwrap();
        conn.execute("UPDATE members SET is_active=0 WHERE id='b'", [])
            .unwrap();
        assert!(matches!(review(&conn, &run).unwrap(), Review::Human(_)));
        config.announcement = "edited".into();
        save(&conn, None, &config).unwrap();
        assert_eq!(read(&conn, "g").unwrap(), config);
        let mut changed = config.clone();
        changed.review_rules = vec![rule("all", "", "b")];
        assert!(save(&conn, None, &changed).is_err());
        let same = create(&conn, "c", "user_dispatch");
        capture(&conn, &same, &config, "hotfix").unwrap();
        assert!(matches!(review(&conn, &same).unwrap(), Review::Human(_)));
        for kind in ["review_request", "delegation_summary", "workflow"] {
            let run = create(&conn, "a", kind);
            capture(&conn, &run, &config, "hotfix").unwrap();
            assert_eq!(review(&conn, &run).unwrap(), Review::None);
            assert!(prompt(&conn, &run).unwrap().contains("edited"));
        }
    }

    #[test]
    fn conflict_words_are_literal_case_insensitive_and_stably_ordered() {
        let mut config = config("g");
        config.conflict_keywords.push(".*".into());
        assert_eq!(
            conflicts(&config, "上线并 DEPLOY deploy"),
            ["Deploy", "上线"]
        );
        assert_eq!(conflicts(&config, ".*"), [".*"]);
        assert!(conflicts(&config, "ordinary").is_empty());
    }
}
