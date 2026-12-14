//! Trusted workflow entry points shared by Web, desktop and chat commands.
use super::{
    self as flow, ApproveWavesInput, CreateVersionInput, ProjectVersion, UpdateRoadmapInput,
    VersionBoard, Wave,
};
use crate::db::{self, AppResult};
use crate::groups::{rules, version_binding};
use crate::models::{ChatEvent, Group};
use crate::plugins::{require_workflow_service, workflow::WorkflowService};
use crate::scheduler::{self, SchedulerState};
use rusqlite::{params, Connection, TransactionBehavior};
use serde_json::{json, Value};
use std::path::Path;

#[derive(Debug)]
pub(crate) enum Error {
    NotFound(String),
    Denied(String),
    Invalid(String),
    Storage(String),
    Kernel(String),
}
impl From<Error> for String {
    fn from(error: Error) -> Self {
        match error {
            Error::NotFound(e)
            | Error::Denied(e)
            | Error::Invalid(e)
            | Error::Storage(e)
            | Error::Kernel(e) => e,
        }
    }
}

fn is_manager(conn: &Connection, group: &Group, user: Option<&str>) -> AppResult<bool> {
    if group.is_system || group.archived || group.group_kind != "project" {
        return Ok(false);
    }
    Ok(db::is_admin_user(conn, user.unwrap_or("seed-user-root"))?
        || rules::creator(conn, &group.id, user)?)
}

pub(crate) fn require_manager(
    conn: &Connection,
    group: &Group,
    web_user: Option<&str>,
    sender: Option<&str>,
) -> AppResult<()> {
    if !is_manager(conn, group, web_user)? {
        return Err("仅项目群创建者或平台管理员可管理未归档的项目版本。".into());
    }
    // Managing a project as platform admin does not authorize impersonation.
    if let Some(sender) = sender {
        let valid: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM members WHERE group_id=?1 AND id=?2
             AND auth_user_id=?3 AND kind='user' AND is_active=1 AND roster_hidden=0)",
                params![group.id, sender, web_user.unwrap_or("seed-user-root")],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !valid {
            return Err("只能以本人在该群的活跃成员身份管理版本。".into());
        }
    }
    Ok(())
}

pub(super) enum Target<'a> {
    Project(&'a str),
    Version(&'a str),
    Wave(&'a str),
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AcceptanceInput {
    pub action: String,
    pub sender_member_id: String,
    pub report_id: Option<String>,
    pub reason: Option<String>,
}

pub(crate) struct Versions<'a> {
    pub path: &'a Path,
    pub user: Option<&'a str>,
}

impl Versions<'_> {
    pub(super) fn group(&self, group_id: &str) -> Result<Group, Error> {
        let conn = db::open_db(self.path).map_err(Error::Storage)?;
        if let Some(user) = self.user {
            db::require_group_access(&conn, user, group_id).map_err(Error::Denied)?;
        }
        db::get_group(&conn, group_id).map_err(Error::NotFound)
    }

    pub async fn board(&self, group_id: &str) -> Result<VersionBoard, Error> {
        let group = self.group(group_id)?;
        let service = require_workflow_service().map_err(Error::Kernel)?;
        let board = if group.archived {
            // Several groups can share a workspace. A historical reader must
            // not inspect another project's current Git state through it.
            service.board_with_git(
                self.path,
                &group,
                crate::git_inspect::GitSnapshot::unavailable("群已归档，仅显示版本历史。"),
            )
        } else if self.user.is_some() {
            let git = flow::git_binding::web_snapshot(&group, self.path)
                .await
                .unwrap_or_else(|_| {
                    crate::git_inspect::GitSnapshot::unavailable(
                        "Web Git 暂不可用，请检查项目授权和仓库。仍可管理版本。",
                    )
                });
            service.board_with_git(self.path, &group, git)
        } else {
            service.board(self.path, &group)
        }
        .map_err(Error::Storage)?;
        self.checked_board(&group, board)
    }

    // Git inspection may outlive a change of membership, workspace or archive
    // state. Bind the response and its management flag to one fresh snapshot.
    fn checked_board(&self, group: &Group, mut board: VersionBoard) -> Result<VersionBoard, Error> {
        let conn = db::open_db(self.path).map_err(Error::Storage)?;
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| Error::Storage(e.to_string()))?;
        if let Some(user) = self.user {
            db::require_group_access(&tx, user, &group.id).map_err(Error::Denied)?;
            if !db::is_admin_user(&tx, user).map_err(Error::Storage)? {
                board.workspace_shared_with.clear();
            }
        }
        let current = db::get_group(&tx, &group.id).map_err(Error::NotFound)?;
        if current.workspace_path != group.workspace_path || current.archived != group.archived {
            return Err(Error::Invalid(
                "群状态或工作区已变更，请刷新版本页。".into(),
            ));
        }
        board.can_manage = is_manager(&tx, &current, self.user).map_err(Error::Storage)?;
        Ok(board)
    }

    pub(super) fn change<T>(
        &self,
        target: Target<'_>,
        sender: Option<&str>,
        write: impl FnOnce(&WorkflowService, &Connection, &Group) -> AppResult<T>,
    ) -> Result<T, Error> {
        let service = require_workflow_service().map_err(Error::Kernel)?;
        let mut conn = db::open_db(self.path).map_err(Error::Storage)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| Error::Storage(e.to_string()))?;
        let group_id = match target {
            Target::Project(id) => id.to_owned(),
            Target::Version(id) => {
                flow::get_version(&tx, id)
                    .map_err(Error::NotFound)?
                    .group_id
            }
            Target::Wave(id) => flow::get_wave(&tx, id).map_err(Error::NotFound)?.group_id,
        };
        if let Some(user) = self.user {
            db::require_group_access(&tx, user, &group_id).map_err(Error::Denied)?;
        }
        let group = db::get_group(&tx, &group_id).map_err(Error::NotFound)?;
        require_manager(&tx, &group, self.user, sender).map_err(Error::Denied)?;
        let result = write(&service, &tx, &group).map_err(Error::Invalid)?;
        tx.commit().map_err(|e| Error::Storage(e.to_string()))?;
        Ok(result)
    }

    pub async fn create(&self, input: &CreateVersionInput) -> Result<ProjectVersion, Error> {
        let target = Target::Project(&input.group_id);
        let sender = input.requester_member_id.as_deref();
        if input.mode.as_deref() == Some("import") {
            let group = self.group(&input.group_id)?;
            require_manager(
                &db::open_db(self.path).map_err(Error::Storage)?,
                &group,
                self.user,
                sender,
            )
            .map_err(Error::Denied)?;
            let git = if self.user.is_some() {
                flow::git_binding::web_snapshot(&group, self.path)
                    .await
                    .map_err(|_| {
                        Error::Invalid("无法读取 Web Git 仓库，请检查项目授权和提交记录。".into())
                    })?
            } else {
                crate::git_inspect::inspect_workspace(&group.workspace_path)
            };
            return self.change(target, sender, |s, c, g| {
                if g.workspace_path != group.workspace_path {
                    return Err("工作区已变更，请重新导入。".into());
                }
                s.import_with_git(c, g, input, &git)
            });
        }
        self.change(target, sender, |s, c, g| s.create_version(c, g, input))
    }

    pub fn accept_suggestion(&self, group_id: &str, run_id: &str) -> Result<ProjectVersion, Error> {
        self.change(Target::Project(group_id), None, |_, c, g| {
            use rusqlite::OptionalExtension;
            let requester: Option<String> = c
                .query_row(
                    "SELECT id FROM members WHERE group_id=?1 AND auth_user_id=?2
                    AND is_active=1 AND roster_hidden=0 AND kind='user' ORDER BY rowid LIMIT 1",
                    params![g.id, self.user.unwrap_or("seed-user-root")],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            flow::suggestions::accept(c, group_id, run_id, requester.as_deref())
        })
    }
    pub fn select(&self, group_id: &str, version_id: &str) -> Result<ProjectVersion, Error> {
        self.change(Target::Project(group_id), None, |_, c, _| {
            flow::versions::select(c, group_id, version_id)?;
            flow::versions::require_current(c, version_id)
        })
    }
    pub fn roadmap(&self, id: &str, input: &UpdateRoadmapInput) -> Result<ProjectVersion, Error> {
        self.change(
            Target::Version(id),
            input.requester_member_id.as_deref(),
            |s, c, _| s.update_roadmap(c, id, input),
        )
    }
    pub fn cancel(&self, id: &str, sender: Option<&str>) -> Result<ProjectVersion, Error> {
        self.change(Target::Version(id), sender, |s, c, _| s.cancel_ask(c, id))
    }
    pub fn approve(
        &self,
        id: &str,
        sender: Option<&str>,
        input: ApproveWavesInput,
    ) -> Result<Value, Error> {
        self.change(Target::Version(id), sender, |_, c, _| {
            let (version, waves) = flow::approve_waves(c, id, &input)?;
            Ok(json!({"version":version,"waves":waves}))
        })
    }
    pub fn pause_wave(&self, id: &str) -> Result<Wave, Error> {
        self.change(Target::Wave(id), None, |s, c, _| s.pause_wave(c, id))
    }
    pub fn advance(&self, id: &str) -> Result<Wave, Error> {
        self.change(Target::Wave(id), None, |_, c, _| {
            flow::advance_wave_phase(c, id)
        })
    }
    pub fn pause(&self, id: &str) -> Result<Value, Error> {
        self.change(Target::Version(id), None, |_, c, _| {
            flow::pause_version_roadmap(c, id)?;
            Ok(json!({"ok":true}))
        })
    }
    pub fn accept(
        &self,
        sched: &SchedulerState,
        id: &str,
        input: &AcceptanceInput,
    ) -> Result<flow::acceptance::Acceptance, Error> {
        let sender = &input.sender_member_id;
        let (result, group) = self.change(Target::Version(id), Some(sender), |_, c, g| {
            let v = flow::versions::require_current(c, id)?;
            let result = flow::acceptance::decide(
                c,
                g,
                &v,
                sender,
                &input.action,
                input.report_id.as_deref(),
                input.reason.as_deref(),
            )?;
            Ok((result, g.id.clone()))
        })?;
        scheduler::emit(sched, ChatEvent::bare("group_updated", &group));
        if input.action == "recheck" {
            scheduler::schedule_group(sched.clone(), group);
        }
        Ok(result)
    }
    pub fn release(
        &self,
        id: &str,
        sender: Option<&str>,
        tag: Option<String>,
    ) -> Result<ProjectVersion, Error> {
        self.change(Target::Version(id), sender, |s, c, _| {
            s.mark_released(c, id, tag)
        })
    }

    pub fn kickoff(
        &self,
        sched: &SchedulerState,
        action: Kickoff<'_>,
        sender: &str,
    ) -> Result<Value, Error> {
        let target = match action {
            Kickoff::Ask(id) | Kickoff::Play(id) => Target::Version(id),
            Kickoff::Wave(id) => Target::Wave(id),
        };
        let (response, event) = self.change(target, Some(sender), |service, conn, group| {
            let wave = match action {
                Kickoff::Ask(id) => {
                    let v = service.start_ask(conn, group, id)?;
                    let (run, event) = enqueue(
                        conn,
                        group,
                        sender,
                        &v.id,
                        &flow::build_ask_kickoff_prompt(&v),
                    )?;
                    flow::ask::kickoff(conn, &run)?;
                    return Ok((json!({"version":v,"runId":run}), event));
                }
                Kickoff::Wave(id) => service.play_wave(conn, id)?,
                Kickoff::Play(id) => {
                    flow::play_version_roadmap(conn, id)?.ok_or("当前版本没有待执行的 Wave。")?
                }
            };
            if wave.group_id != group.id {
                return Err("版本不属于本群。".into());
            }
            let run = flow::wave::start(conn, group, sender, &wave)?;
            let wave = flow::get_wave(conn, &wave.id)?;
            let event = ChatEvent::bare("group_updated", &group.id);
            Ok((json!({"wave":wave,"runId":run}), event))
        })?;
        // Only notify either UI and wake the worker after a successful commit.
        let group = event.group_id.clone();
        scheduler::emit(sched, event);
        scheduler::schedule_group(sched.clone(), group);
        Ok(response)
    }
}

pub(crate) enum Kickoff<'a> {
    Ask(&'a str),
    Wave(&'a str),
    Play(&'a str),
}

pub(super) fn administrator<'a>(conn: &Connection, group: &'a Group) -> AppResult<&'a str> {
    let member = group
        .admin_member_id
        .as_deref()
        .ok_or("未设置管理员 Agent")?;
    if !crate::groups::admin::manager_identity(conn, &group.id, member)? {
        return Err("项目管理员身份无效，请重新指定本群的管理员 Agent。".into());
    }
    Ok(member)
}

fn enqueue(
    conn: &Connection,
    group: &Group,
    sender: &str,
    version: &str,
    prompt: &str,
) -> AppResult<(String, ChatEvent)> {
    let admin = administrator(conn, group)?;
    if !rules::assignable(conn, &group.id, admin)? {
        return Err("本群管理员 Agent 已不可用。".into());
    }
    let name: String = conn
        .query_row(
            "SELECT display_name FROM members WHERE id=?1",
            [admin],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let msg = db::id();
    conn.execute(
        "INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
          VALUES(?1,?2,?3,?4,'completed',?5)",
        params![
            msg,
            group.id,
            sender,
            format!("@{name} {prompt}"),
            db::now()
        ],
    )
    .map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO mentions(message_id,member_id) VALUES(?1,?2)",
        params![msg, admin],
    )
    .map_err(|e| e.to_string())?;
    let run = db::create_task_run(conn, &group.id, &msg, admin, None, 0)?;
    version_binding::bind(conn, &run, version)?;
    let event = ChatEvent {
        message_id: Some(msg),
        status: Some("completed".into()),
        ..ChatEvent::bare("message_created", &group.id)
    };
    Ok((run, event))
}

pub(super) fn require_step_owner(conn: &Connection, group: &Group, sender: &str) -> AppResult<()> {
    use rusqlite::OptionalExtension;
    let user: String = conn
        .query_row(
            "SELECT m.auth_user_id FROM members m JOIN users u ON u.id=m.auth_user_id
         WHERE m.group_id=?1 AND m.id=?2 AND m.kind='user' AND m.is_active=1 AND m.roster_hidden=0",
            params![group.id, sender],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or("Wave 发起人已不在当前群。")?;
    require_manager(conn, group, Some(&user), Some(sender))
}

// All steps in a play session share one authenticated user root, so a
// termination cannot cancel unrelated requests or miss later assignments.
pub(super) fn enqueue_step(
    conn: &Connection,
    group: &Group,
    sender: &str,
    version: &str,
    member: &str,
    instruction: &str,
    root: Option<&str>,
) -> AppResult<String> {
    require_step_owner(conn, group, sender)?;
    let current = flow::versions::require_current(conn, version)?;
    if current.group_id != group.id || !flow::approval::approved(conn, version)? {
        return Err("当前路线图未经授权。".into());
    }
    if !rules::assignable(conn, &group.id, member)? {
        return Err("本轮执行者已不可用。".into());
    }
    let run = if let Some(root) = root {
        let owned: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages m JOIN task_runs r ON r.root_message_id=m.id
             JOIN run_events e ON e.run_id=r.id AND e.kind='wave_step'
             JOIN run_events v ON v.run_id=r.id AND v.kind='version_binding'
               AND v.run_id IN (SELECT run_id FROM run_events WHERE kind='version_binding'
                 GROUP BY run_id HAVING count(*)=1)
             WHERE m.id=?1 AND m.sender_member_id=?2 AND m.group_id=?3 AND r.group_id=?3
              AND m.parent_run_id IS NULL AND m.status='completed' AND
              CASE WHEN json_valid(v.payload) THEN json_extract(v.payload,'$.versionId') END=?4
              AND NOT EXISTS(SELECT 1 FROM run_events t WHERE t.run_id=r.id AND t.kind='queue_terminated'))",
            params![root,sender,group.id,version], |r|r.get(0),
        ).map_err(|e|e.to_string())?;
        if !owned {
            return Err("Wave 的原始需求已失效。".into());
        }
        let id = db::create_task_run(conn, &group.id, root, member, None, 0)?;
        version_binding::bind(conn, &id, version)?;
        id
    } else {
        if group.admin_member_id.as_deref() != Some(member) {
            return Err("Wave 需要由本群管理员规划。".into());
        }
        enqueue(conn, group, sender, version, instruction)?.0
    };
    db::insert_run_event(conn, &run, "user_dispatch", "{}")?;
    crate::groups::queue::write_instruction(conn, &run, instruction)?;
    Ok(run)
}

pub(super) fn enqueue_precheck(
    conn: &Connection,
    g: &Group,
    sender: &str,
    version: &str,
) -> AppResult<String> {
    require_step_owner(conn, g, sender)?;
    let v = flow::versions::require_current(conn, version)?;
    if v.group_id != g.id
        || !matches!(
            v.status.as_str(),
            "awaiting_acceptance" | "awaiting_release"
        )
    {
        return Err("当前版本尚未完成全部 Wave。".into());
    }
    let prompt = format!("请预验收版本 {} 的完整交付报告。", v.name);
    let (id, _) = enqueue(conn, g, sender, version, &prompt)?;
    db::insert_run_event(conn, &id, "user_dispatch", "{}")?;
    crate::groups::queue::write_instruction(conn, &id, &prompt)?;
    Ok(id)
}

#[cfg(test)]
#[test]
fn archived_history_rechecks_late_board_membership_and_archive_state() {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
      VALUES('g','G','shared','u',1);
    INSERT INTO users(id,username,password_hash,created_at,is_admin) VALUES('owner','owner','x',1,0);
    INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
      VALUES('u','g','user','owner','','',1,'owner');").unwrap();
    let access = Versions {
        path: file.path(),
        user: Some("owner"),
    };
    let group = access.group("g").unwrap();
    let board = flow::board_with_git(
        file.path(),
        &group,
        crate::git_inspect::GitSnapshot::unavailable("offline"),
    )
    .unwrap();
    assert!(
        access
            .checked_board(&group, board.clone())
            .unwrap()
            .can_manage
    );
    c.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    assert!(matches!(
        access.checked_board(&group, board.clone()),
        Err(Error::Invalid(_))
    ));
    c.execute("UPDATE groups SET archived=0 WHERE id='g'", [])
        .unwrap();
    c.execute("UPDATE members SET is_active=0 WHERE id='u'", [])
        .unwrap();
    assert!(matches!(
        access.checked_board(&group, board),
        Err(Error::Denied(_))
    ));
}
