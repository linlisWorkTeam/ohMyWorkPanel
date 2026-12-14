//! A planning turn is pinned at dispatch, then consumed only by the reviewed
//! delivery. Rotating the token invalidates queued or late answers without
//! deleting messages, historic runs or user-edited roadmap fields.
use super::{approval, versions};
use crate::{
    db::{self, AppResult},
    groups::{admin::manager_identity, conversation, handoff},
    models::TaskRun,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub run_id: String,
    pub question: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub run_id: String,
    pub what: String,
    pub who: String,
    pub how: String,
    pub one_liner: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clarification {
    pub version_id: String,
    pub requester_member_id: String,
    pub admin_member_id: String,
    pub turns: Vec<Turn>,
    pub draft: Option<Draft>,
}

#[derive(Default, Serialize, Deserialize)]
struct Session {
    token: String,
    account: String,
    active: Option<Clarification>,
    inputs: Vec<String>,
}

#[derive(Serialize, Deserialize, PartialEq)]
struct Source {
    group: String,
    version: String,
    requester: String,
    account: String,
    admin: String,
    root: String,
}

#[derive(Serialize, Deserialize)]
struct Pin {
    source: Source,
    token: String,
    active: bool,
}

fn key(version: &str) -> String {
    format!("version.clarification.{version}")
}

fn load(conn: &Connection, version: &str) -> AppResult<Session> {
    match db::get_setting_str(conn, &key(version))? {
        Some(raw) => serde_json::from_str(&raw).map_err(|e| e.to_string()),
        None => Ok(Session::default()),
    }
}

fn save(conn: &Connection, version: &str, state: &Session) -> AppResult<()> {
    db::set_setting_str(
        conn,
        &key(version),
        &serde_json::to_string(state).map_err(|e| e.to_string())?,
    )
}

pub(crate) fn clear(conn: &Connection, version: &str) -> AppResult<()> {
    save(
        conn,
        version,
        &Session {
            token: db::id(),
            ..Session::default()
        },
    )
}

pub(crate) fn manager_changed(conn: &Connection, group: &str) -> AppResult<()> {
    for version in versions::candidates(conn, group)? {
        clear(conn, &version)?;
        conn.execute("UPDATE project_versions SET status='planning',updated_at=?1 WHERE id=?2 AND status='asking'",
            params![db::now(),version]).map_err(|e|e.to_string())?;
    }
    Ok(())
}

// Recheck identity, input ownership and administrator on every use. A user
// cannot claim another member or pass an Agent-authored message as a reply.
fn source(conn: &Connection, run: &str) -> AppResult<Option<Source>> {
    let sql="SELECT g.id,v.id,u.id,u.auth_user_id,a.id,m.id
        FROM task_runs t JOIN groups g ON g.id=t.group_id AND g.admin_member_id=t.agent_member_id
        JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id
        LEFT JOIN agent_profiles p ON p.member_id=a.id
        JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
        JOIN members u ON u.id=m.sender_member_id AND u.group_id=t.group_id
        JOIN run_events b ON b.run_id=t.id AND b.kind='version_binding'
          AND NOT EXISTS(SELECT 1 FROM run_events other WHERE other.run_id=b.run_id
            AND other.kind=b.kind AND other.rowid<>b.rowid)
        JOIN project_versions v ON v.group_id=g.id AND v.id=
           CASE WHEN json_valid(b.payload) THEN json_extract(b.payload,'$.versionId') END
        WHERE t.id=?1 AND t.parent_run_id IS NULL AND t.depth=0
          AND a.kind='agent' AND a.is_active=1 AND a.roster_hidden=0 AND COALESCE(p.system_locked,0)=0
          AND m.parent_run_id IS NULL AND m.status='completed'
          AND u.kind='user' AND u.is_active=1 AND u.roster_hidden=0 AND length(u.auth_user_id)>0
          AND v.status IN ('planning','asking')
          AND NOT EXISTS(SELECT 1 FROM waves WHERE version_id=v.id)
          AND NOT EXISTS(SELECT 1 FROM app_settings WHERE key='version.approved.'||v.id)
          AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind IN
              ('review_decision','review_request','queue_terminated','delegated','delegation_summary'))";
    let row = conn
        .query_row(sql, [run], |r| {
            Ok(Source {
                group: r.get(0)?,
                version: r.get(1)?,
                requester: r.get(2)?,
                account: r.get(3)?,
                admin: r.get(4)?,
                root: r.get(5)?,
            })
        })
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(src) = row else { return Ok(None) };
    if !manager_identity(conn, &src.group, &src.admin)? {
        return Ok(None);
    }
    let candidates = versions::candidates(conn, &src.group)?;
    Ok((candidates.len() == 1 && candidates[0] == src.version).then_some(src))
}

fn agrees(state: &Session, src: &Source, asking: bool) -> bool {
    match &state.active {
        Some(info) => {
            asking
                && info.admin_member_id == src.admin
                && info.version_id == src.version
                && info.requester_member_id == src.requester
                && state.account == src.account
        }
        None => !asking,
    }
}

fn session_for(src: &Source) -> Clarification {
    Clarification {
        version_id: src.version.clone(),
        requester_member_id: src.requester.clone(),
        admin_member_id: src.admin.clone(),
        turns: vec![],
        draft: None,
    }
}

pub(crate) fn kickoff(conn: &Connection, run_id: &str) -> AppResult<()> {
    let src = source(conn, run_id)?.ok_or("澄清发起人或项目管理员已变化。")?;
    if super::get_version(conn, &src.version)?.status != "asking"
        || load(conn, &src.version)?.active.is_some()
    {
        return Err("请先处理已开始的澄清。".into());
    }
    let state = Session {
        token: db::id(),
        account: src.account.clone(),
        active: Some(session_for(&src)),
        inputs: vec![],
    };
    save(conn, &src.version, &state)?;
    // Explicit Ask runs must pass through the same queue and review rules.
    db::insert_run_event(conn, run_id, "user_dispatch", "{}")?;
    pin(conn, run_id)
}

pub(crate) fn pin(conn: &Connection, run_id: &str) -> AppResult<()> {
    let Some(src) = source(conn, run_id)? else {
        return Ok(());
    };
    let state = load(conn, &src.version)?;
    let active = super::get_version(conn, &src.version)?.status == "asking";
    if agrees(&state, &src, active) {
        let pin = Pin {
            source: src,
            token: state.token,
            active,
        };
        db::insert_run_event(
            conn,
            run_id,
            "ask_turn",
            &serde_json::to_string(&pin).map_err(|e| e.to_string())?,
        )?;
    }
    Ok(())
}

fn pinned(conn: &Connection, run: &str) -> AppResult<Option<Pin>> {
    let raw:Option<String>=conn.query_row(
        "SELECT payload FROM run_events WHERE run_id=?1 AND kind='ask_turn' ORDER BY rowid LIMIT 1",
        [run],|r|r.get(0)
    ).optional().map_err(|e|e.to_string())?;
    raw.map(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
        .transpose()
}

// Recheck earlier turns as well as the current one. A stored session
// cannot grant authority to an ambiguous draft or question after restart.
fn history_bound(conn: &Connection, group: &str, data: &Clarification) -> AppResult<bool> {
    let runs: Vec<_> = data
        .turns
        .iter()
        .map(|turn| &turn.run_id)
        .chain(data.draft.iter().map(|draft| &draft.run_id))
        .collect();
    if runs.is_empty() {
        return Ok(true);
    }
    let sql = format!(
        "SELECT count(*)=json_array_length(?3) FROM ({})
        WHERE version=?2 AND run_id IN (SELECT value FROM json_each(?3))",
        crate::groups::version_binding::SCOPES
    );
    conn.query_row(
        &sql,
        params![
            group,
            data.version_id,
            serde_json::to_string(&runs).map_err(|e| e.to_string())?
        ],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

fn validated(conn: &Connection, run: &str, pin: &Pin) -> AppResult<Option<Session>> {
    let src = &pin.source;
    if source(conn, run)?.as_ref() != Some(src) {
        return Ok(None);
    }
    let state = load(conn, &src.version)?;
    if let Some(active) = &state.active {
        if !history_bound(conn, &src.group, active)? {
            return Ok(None);
        }
    }
    let asking = super::get_version(conn, &src.version)?.status == "asking";
    Ok(
        (state.token == pin.token && asking == pin.active && agrees(&state, src, asking))
            .then_some(state),
    )
}

pub(crate) fn busy(conn: &Connection, version: &str) -> AppResult<bool> {
    let state = load(conn, version)?;
    let sql = "SELECT EXISTS(SELECT 1 FROM task_runs t JOIN run_events e ON e.run_id=t.id
          WHERE e.kind='ask_turn' AND t.status IN ('queued','running','awaiting_review')
            AND CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.source.version')=?1
                AND json_extract(e.payload,'$.token')=?2 END)";
    conn.query_row(sql, params![version, state.token], |r| r.get(0))
        .map_err(|e| e.to_string())
}

pub(crate) fn view(conn: &Connection, version: &str) -> AppResult<Option<Clarification>> {
    let state = load(conn, version)?;
    let Some(data) = state.active else {
        return Ok(None);
    };
    if data.version_id != version {
        return Ok(None);
    }
    let v = super::get_version(conn, version)?;
    let candidates = versions::candidates(conn, &v.group_id)?;
    if v.status != "asking" || candidates.len() != 1 || candidates[0] != version {
        return Ok(None);
    }
    let sql = "SELECT EXISTS(SELECT 1 FROM groups g
        JOIN members u ON u.group_id=g.id AND u.id=?2 AND u.auth_user_id=?3
        JOIN members a ON a.group_id=g.id AND a.id=g.admin_member_id AND a.id=?4
        WHERE g.id=?1 AND u.kind='user' AND u.is_active=1 AND u.roster_hidden=0
          AND a.kind='agent' AND a.is_active=1 AND a.roster_hidden=0)";
    let valid: bool = conn
        .query_row(
            sql,
            params![
                v.group_id,
                data.requester_member_id,
                state.account,
                data.admin_member_id
            ],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    // An archived board is historical. A live draft is also an approval input.
    if valid
        && !db::group_archived(conn, &v.group_id)?
        && !manager_identity(conn, &v.group_id, &data.admin_member_id)?
    {
        return Ok(None);
    }
    Ok((valid && history_bound(conn, &v.group_id, &data)?).then_some(data))
}

pub(crate) fn review_draft(conn: &Connection, version: &str, run: &str) -> AppResult<()> {
    let draft = view(conn, version)?
        .and_then(|state| state.draft)
        .ok_or("初稿已失效。")?;
    if draft.run_id != run {
        return Err("初稿已变更，请重新审核。".into());
    }
    db::insert_run_event(conn, run, "roadmap_reviewed", "{}")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    question: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Plan {
    what: String,
    who: String,
    how: String,
    one_liner: String,
}

enum Action {
    Question(String),
    Plan(Plan),
}

fn control(line: &str) -> bool {
    line.starts_with("ask ") || line.starts_with("roadmap ")
}

pub(crate) fn contains_control(text: &str) -> bool {
    (text.contains("!ask ") || text.contains("!roadmap "))
        && handoff::command_lines(text, "!").any(|(_, command)| command.is_some_and(control))
}

fn field(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= 2000 && !text.chars().any(char::is_control)
}

fn parse(text: &str) -> Option<Action> {
    let mut lines = handoff::command_lines(text.trim_end(), "!");
    while let Some((_, line)) = lines.next() {
        let Some(command) = line else { continue };
        if command.starts_with("review @") {
            continue;
        }
        if lines.next().is_some() || command.len() > 16384 {
            return None;
        }
        if let Some(body) = command.strip_prefix("ask ") {
            let q: Question = serde_json::from_str(body).ok()?;
            return (field(&q.question) && q.question.chars().count() <= 512)
                .then(|| Action::Question(q.question.trim().into()));
        }
        let plan: Plan = serde_json::from_str(command.strip_prefix("roadmap ")?).ok()?;
        return ([&plan.what, &plan.who, &plan.how, &plan.one_liner]
            .into_iter()
            .all(|s| field(s))
            && plan.one_liner.chars().count() <= 512)
            .then_some(Action::Plan(plan));
    }
    None
}

pub(crate) fn fallback(text: &str) -> String {
    match parse(text) {
        Some(Action::Question(q)) => q,
        Some(Action::Plan(_)) => "路线图初稿已提交。".into(),
        None => "未能识别有效的澄清内容。".into(),
    }
}

pub(crate) fn review_text(text: &str) -> Option<String> {
    if !contains_control(text) {
        return None;
    }
    match parse(text)? {
        Action::Question(q) => Some(format!("澄清问题：{q}")),
        Action::Plan(p) => Some(format!(
            "路线图初稿\nWhat：{}\nWho：{}\nHow：{}\n一句话：{}",
            p.what, p.who, p.how, p.one_liner
        )),
    }
}

pub(crate) fn followup(conn: &Connection, id: &str) -> AppResult<bool> {
    Ok(pinned(conn, id)?.is_some_and(|p| p.active))
}

pub(crate) fn reserved(conn: &Connection, run: &TaskRun, text: &str) -> AppResult<bool> {
    Ok(contains_control(text) || followup(conn, &run.id)?)
}

// A request cleared between dispatch and claim must never become an
// ordinary executable instruction with a different manager's history.
pub(crate) fn retire(conn: &Connection, id: &str) -> AppResult<bool> {
    let Some(pin) = pinned(conn, id)? else {
        return Ok(false);
    };
    if pin.active && validated(conn, id, &pin)?.is_none() {
        db::cancel_run_in_tx(conn, id)?;
        return Ok(true);
    }
    Ok(false)
}

pub(crate) fn instructions(conn: &Connection, run: &TaskRun) -> AppResult<Option<&'static str>> {
    let Some(pin) = pinned(conn, &run.id)? else {
        return Ok(None);
    };
    let Some(state) = validated(conn, &run.id, &pin)? else {
        return Ok(None);
    };
    if state.active.is_some_and(|session| session.draft.is_some()) {
        return Ok(Some(
            "\n已有路线图初稿在等用户审核。只回答本轮问题，不得替换初稿、审批、委派或执行。",
        ));
    }
    Ok(Some(
        r#"
项目需求规划时，可根据当前需求判断是否需要澄清。需要追问时，正文写明问题，最后一行写 !ask {"question":"一个具体问题"}。信息已足够时可在最后一行写 !roadmap {"what":"范围","who":"负责者","how":"方案","oneLiner":"一句话"}。选择一项，替换示例文字，全部字段非空单行，不加代码围栏。澄清和初稿须等用户审核，不能执行、委派、交接或同时发起其他操作。"#,
    ))
}

pub(crate) fn history(conn: &Connection, run: &TaskRun) -> AppResult<Option<String>> {
    let Some(pin) = pinned(conn, &run.id)?.filter(|p| p.active) else {
        return Ok(None);
    };
    let state = validated(conn, &run.id, &pin)?.ok_or("当前澄清已结束或用户已经变更。")?;
    let session = state.active.ok_or("当前澄清已结束。")?;
    let mut history = String::new();
    for (turn, input) in session.turns.iter().zip(state.inputs) {
        history.push_str(&format!("发起人：{input}\n管理员：{}\n", turn.question));
    }
    Ok(Some(history))
}

// Called only from the same publication path used by approved outputs.
// Consume even invalid or stale control messages: they cannot fall through
// and publish a second, unrelated action.
pub(crate) fn publish(conn: &Connection, run: &TaskRun, output: &str) -> AppResult<bool> {
    if !reserved(conn, run, output)? {
        return Ok(false);
    }
    let Some(action) = parse(output) else {
        return Ok(true);
    };
    let Some(pin) = pinned(conn, &run.id)? else {
        return Ok(true);
    };
    let Some(mut state) = validated(conn, &run.id, &pin)? else {
        return Ok(true);
    };
    let src = &pin.source;
    let info = state.active.get_or_insert_with(|| session_for(src));
    if info.draft.is_some() {
        return Ok(true);
    }
    match action {
        Action::Question(question) => {
            state.inputs.push(conversation::planning_input(conn, run)?);
            info.turns.push(Turn {
                run_id: run.id.clone(),
                question,
            });
        }
        Action::Plan(p) => {
            info.draft = Some(Draft {
                run_id: run.id.clone(),
                what: p.what,
                who: p.who,
                how: p.how,
                one_liner: p.one_liner,
            });
        }
    }
    state.account = src.account.clone();
    state.token = db::id();
    approval::forget_review(conn, &src.version)?;
    conn.execute(
        "UPDATE project_versions SET status='asking',updated_at=?1 WHERE id=?2",
        params![db::now(), src.version],
    )
    .map_err(|e| e.to_string())?;
    save(conn, &src.version, &state)?;
    db::insert_run_event(conn, &run.id, "ask_published", "{}")?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        db,
        groups::{admin, completion, dispatch, handoff, version_binding},
        workflow::{get_version, versions},
    };
    use rusqlite::params;

    const ASK: &str = r#"!ask {"question":"支持哪些平台？"}"#;
    const PLAN: &str =
        r#"!roadmap {"what":"桌面","who":"用户","how":"双击","oneLiner":"离线启动"}"#;

    fn fixture() -> (tempfile::NamedTempFile, Connection) {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES
                ('g','G','shared','u','a',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
                ('u','g','user','Owner','','',1,'seed-user-root'),('x','g','user','Other','','',1,'other'),
                ('a','g','agent','A','','',1,NULL),('b','g','agent','B','','',1,NULL);
             INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES
                ('a','codex','ready',1),('b','claude-code','ready',1);
             INSERT INTO project_versions(id,group_id,name,kind,status,what,created_at,updated_at) VALUES
                ('v','g','v1','draft','planning','user edit',1,1);"
        ).unwrap();
        (file, conn)
    }

    fn send(conn: &mut Connection, text: &str) -> String {
        dispatch::send_with_fixture_cli(conn, "g", "u", text.into(), &[], None)
            .unwrap()
            .result
            .run_ids
            .remove(0)
    }

    fn finish(conn: &mut Connection, id: &str, output: &str) {
        let message = db::id();
        conn.execute("INSERT INTO messages SELECT ?1,group_id,agent_member_id,id,?2,'streaming',3 FROM task_runs WHERE id=?3",params![message,output,id]).unwrap();
        conn.execute(
            "UPDATE task_runs SET status='running',output_message_id=?1 WHERE id=?2",
            params![message, id],
        )
        .unwrap();
        completion::finish(conn, id).unwrap().unwrap();
    }

    #[test]
    fn question_notice_is_personal_and_expires_on_reply_or_draft() {
        use crate::operations::notifications::{feed, target};
        let (file, mut c) = fixture();
        let list = |user: Option<&str>| {
            let mut conn = db::open_db(file.path()).unwrap();
            let tx = conn.transaction().unwrap();
            let values = serde_json::to_value(feed(&tx, user, None).unwrap()).unwrap();
            values
                .as_array()
                .unwrap()
                .iter()
                .filter(|item| item["kind"] == "question")
                .cloned()
                .collect::<Vec<_>>()
        };
        let detail = |id: &str| {
            let mut conn = db::open_db(file.path()).unwrap();
            let tx = conn.transaction().unwrap();
            serde_json::to_value(target(&tx, None, id).unwrap()).unwrap()
        };
        let simple = send(&mut c, "plain");
        finish(&mut c, &simple, "需要确认吗？");
        assert!(list(None).is_empty());
        let first = send(&mut c, "first");
        finish(&mut c, &first, ASK);
        let items = list(None);
        assert_eq!(items.len(), 1);
        assert!(list(Some("other")).is_empty());
        assert_eq!(items[0]["runId"], first);
        let id = items[0]["id"].as_str().unwrap();
        assert_eq!(detail(id)["body"], "支持哪些平台？");
        let second = send(&mut c, "reply");
        assert!(detail(id).is_null());
        finish(&mut c, &second, ASK);
        assert_ne!(list(None)[0]["id"], id);
        let last = send(&mut c, "draft");
        finish(&mut c, &last, PLAN);
        assert!(list(None).is_empty());
    }

    #[test]
    fn conflicting_versions_cannot_publish_review_or_continue_a_draft() {
        for phase in ["before", "draft", "turn"] {
            let (_file, mut c) = fixture();
            let id = send(&mut c, "plan");
            if phase == "draft" {
                finish(&mut c, &id, PLAN);
                assert!(view(&c, "v").unwrap().unwrap().draft.is_some());
            } else if phase == "turn" {
                finish(
                    &mut c,
                    &id,
                    r#"!ask {"question":"which operating system?"}"#,
                );
                assert_eq!(view(&c, "v").unwrap().unwrap().turns.len(), 1);
            }
            db::insert_run_event(&c, &id, "version_binding", r#"{"versionId":"elsewhere"}"#)
                .unwrap();
            if phase == "before" {
                finish(&mut c, &id, PLAN);
            }
            assert!(view(&c, "v").unwrap().is_none(), "{phase}");
            assert!(review_draft(&c, "v", &id).is_err());
            if phase == "turn" {
                let next = send(&mut c, "Linux");
                finish(&mut c, &next, PLAN);
                assert_eq!(
                    load(&c, "v")
                        .unwrap()
                        .active
                        .unwrap()
                        .draft
                        .map(|d| d.run_id),
                    None
                );
            }
        }
    }

    #[test]
    fn legacy_manager_disguised_bot_cannot_create_or_reopen_an_ask_draft() {
        for delivered in [false, true] {
            let (_file, mut conn) = fixture();
            let id = send(&mut conn, "plan");
            if delivered {
                finish(&mut conn, &id, PLAN);
                assert!(view(&conn, "v").unwrap().unwrap().draft.is_some());
            }
            conn.execute(
                "UPDATE agent_profiles SET adapter='chatbot-custom' WHERE member_id='a'",
                [],
            )
            .unwrap();
            if !delivered {
                finish(&mut conn, &id, PLAN);
                assert_eq!(get_version(&conn, "v").unwrap().status, "planning");
            }
            assert!(view(&conn, "v").unwrap().is_none());
            assert!(review_draft(&conn, "v", &id).is_err());
        }
    }

    #[test]
    fn repeated_turns_survive_restart_and_only_matching_draft_can_be_reviewed() {
        let (file, mut conn) = fixture();
        let first = send(&mut conn, "build");
        assert!(busy(&conn, "v").unwrap());
        finish(&mut conn, &first, ASK);
        assert_eq!(get_version(&conn, "v").unwrap().status, "asking");
        let second = send(&mut conn, "Windows");
        let duplicate = send(&mut conn, "stale answer");
        finish(
            &mut conn,
            &second,
            &ASK.replace("支持哪些平台？", "离线吗？"),
        );
        finish(&mut conn, &duplicate, PLAN);
        drop(conn);
        let mut conn = db::open_db(file.path()).unwrap();
        let state = view(&conn, "v").unwrap().unwrap();
        assert_eq!(state.turns.len(), 2);
        assert_eq!(state.turns[1].question, "离线吗？");
        assert!(state.draft.is_none());
        let final_id = send(&mut conn, "yes");
        finish(&mut conn, &final_id, PLAN);
        let draft = view(&conn, "v").unwrap().unwrap().draft.unwrap();
        assert_eq!(draft.run_id, final_id);
        assert_eq!(draft.one_liner, "离线启动");
        assert_eq!(get_version(&conn, "v").unwrap().what, "user edit");
        assert!(review_draft(&conn, "v", &first).is_err());
        review_draft(&conn, "v", &final_id).unwrap();
        clear(&conn, "v").unwrap();
        assert!(view(&conn, "v").unwrap().is_none());
        assert!(review_draft(&conn, "v", &final_id).is_err());
        assert_eq!(db::get_runs(&conn, "g").unwrap().len(), 4);
    }

    #[test]
    fn manual_ask_is_pinned_to_the_original_requester_and_stale_release_is_ignored() {
        let (_file, mut conn) = fixture();
        conn.execute_batch(
            "UPDATE project_versions SET status='asking' WHERE id='v';
            INSERT INTO messages VALUES ('m','g','u',NULL,'kickoff','completed',2)",
        )
        .unwrap();
        let run = db::create_task_run(&conn, "g", "m", "a", None, 0).unwrap();
        version_binding::bind(&conn, &run, "v").unwrap();
        kickoff(&conn, &run).unwrap();
        finish(&mut conn, &run, ASK);
        let state = view(&conn, "v").unwrap().unwrap();
        assert_eq!(state.requester_member_id, "u");
        assert_eq!(state.turns.len(), 1);
        let reply = send(&mut conn, "answer");
        clear(&conn, "v").unwrap();
        conn.execute(
            "UPDATE project_versions SET status='planning' WHERE id='v'",
            [],
        )
        .unwrap();
        finish(&mut conn, &reply, PLAN);
        assert!(view(&conn, "v").unwrap().is_none());
        assert_eq!(get_version(&conn, "v").unwrap().status, "planning");
    }

    #[test]
    fn only_the_approved_admin_response_can_create_a_draft() {
        let (_file, mut conn) = fixture();
        for decision in ["rejected", "approved"] {
            let id = send(&mut conn, "needs review");
            finish(&mut conn, &id, &format!("!review @B\n{PLAN}"));
            assert!(view(&conn, "v").unwrap().is_none());
            assert!(completion::human_review(&conn, &id, decision).unwrap());
            let published = view(&conn, "v").unwrap().and_then(|state| state.draft);
            assert_eq!(
                published.map(|d| d.run_id),
                (decision == "approved").then_some(id)
            );
        }
    }

    #[test]
    fn cancellation_edit_or_reassigning_then_restoring_the_manager_expires_pending_runs() {
        let (_file, mut conn) = fixture();
        for action in ["save", "reassign", "terminate"] {
            let id = send(&mut conn, "test");
            match action {
                "save" => clear(&conn, "v").unwrap(),
                "reassign" => {
                    admin::set(&conn, "g", Some("b")).unwrap();
                    admin::set(&conn, "g", Some("a")).unwrap();
                }
                _ => db::insert_run_event(&conn, &id, "queue_terminated", "{}").unwrap(),
            }
            finish(&mut conn, &id, ASK);
            assert!(view(&conn, "v").unwrap().is_none(), "{action}");
        }
        let last = send(&mut conn, "genuine");
        finish(&mut conn, &last, PLAN);
        assert_eq!(
            view(&conn, "v").unwrap().unwrap().draft.unwrap().run_id,
            last
        );
    }

    #[test]
    fn false_identity_unbound_member_and_parallel_targets_never_steer_planning() {
        let (_file, mut conn) = fixture();
        assert!(
            dispatch::send_with_fixture_cli(&mut conn, "g", "x", "spoof".into(), &[], None)
                .is_err()
        );
        let relayed = dispatch::send_with_fixture_cli(
            &mut conn,
            "g",
            "x",
            "relayed".into(),
            &[],
            Some("seed-user-root"),
        )
        .unwrap()
        .result
        .run_ids
        .remove(0);
        finish(&mut conn, &relayed, ASK);
        assert!(view(&conn, "v").unwrap().is_none());
        conn.execute("UPDATE members SET auth_user_id=NULL WHERE id='x'", [])
            .unwrap();
        let outsider =
            dispatch::send_with_fixture_cli(&mut conn, "g", "x", "ordinary".into(), &[], None)
                .unwrap()
                .result
                .run_ids
                .remove(0);
        finish(&mut conn, &outsider, PLAN);
        let team = dispatch::send_with_fixture_cli(
            &mut conn,
            "g",
            "u",
            "work".into(),
            &["a".into(), "b".into()],
            None,
        )
        .unwrap()
        .result;
        for id in team.run_ids {
            finish(&mut conn, &id, ASK);
        }
        assert!(view(&conn, "v").unwrap().is_none());
        assert_eq!(get_version(&conn, "v").unwrap().status, "planning");
        assert_eq!(versions::current(&conn, "g").unwrap().as_deref(), Some("v"));
    }

    #[test]
    fn unreviewed_draft_cannot_be_overwritten_or_trigger_delegation() {
        let (_file, mut conn) = fixture();
        let id = send(&mut conn, "build");
        finish(&mut conn, &id, PLAN);
        let delegate = send(&mut conn, "review that plan");
        finish(&mut conn, &delegate, "!delegate @B");
        let replace = send(&mut conn, "what about this?");
        finish(
            &mut conn,
            &replace,
            &PLAN.replace("离线启动", "overwritten"),
        );
        let draft = view(&conn, "v").unwrap().unwrap().draft.unwrap();
        assert_eq!(draft.run_id, id);
        assert_eq!(draft.one_liner, "离线启动");
        assert_eq!(db::get_runs(&conn, "g").unwrap().len(), 3);
    }

    #[test]
    fn a_late_approval_cannot_reopen_or_override_and_failed_publication_rolls_back() {
        let (_file, mut conn) = fixture();
        let id = send(&mut conn, "first");
        finish(&mut conn, &id, &format!("!review @B\n{PLAN}"));
        clear(&conn, "v").unwrap();
        assert!(completion::human_review(&conn, &id, "approved").unwrap());
        assert!(view(&conn, "v").unwrap().is_none());

        let next = send(&mut conn, "retry");
        finish(&mut conn, &next, &format!("!review @B\n{ASK}"));
        conn.execute_batch(
            "CREATE TRIGGER reject_publication BEFORE INSERT ON run_events
            WHEN NEW.kind='ask_published' BEGIN SELECT RAISE(ABORT,'reject'); END;",
        )
        .unwrap();
        assert!(completion::human_review(&conn, &next, "approved").is_err());
        assert!(view(&conn, "v").unwrap().is_none());
        assert_eq!(get_version(&conn, "v").unwrap().status, "planning");
        conn.execute_batch("DROP TRIGGER reject_publication")
            .unwrap();
        assert!(completion::human_review(&conn, &next, "approved").unwrap());
        let stale = send(&mut conn, "withdrawn");
        crate::workflow::cancel_ask(&conn, "v").unwrap();
        assert!(retire(&conn, &stale).unwrap());
        assert!(db::get_runs(&conn, "g")
            .unwrap()
            .iter()
            .any(|run| run.id == stale && run.status == "cancelled"));
        assert!(view(&conn, "v").unwrap().is_none());
    }

    #[test]
    fn authenticated_continuations_keep_user_notes_but_never_import_prior_agent_output() {
        let (_file, mut conn) = fixture();
        let id = send(&mut conn, "confirmed root");
        db::insert_run_event(
            &conn,
            &id,
            "run_append",
            r#"{"instruction":"appended note"}"#,
        )
        .unwrap();
        finish(&mut conn, &id, "not shared");
        let continuation = db::get_runs(&conn, "g")
            .unwrap()
            .into_iter()
            .find(|r| r.status == "queued")
            .unwrap();
        finish(&mut conn, &continuation.id, ASK);
        let next = send(&mut conn, "reply");
        let task = db::get_runs(&conn, "g")
            .unwrap()
            .into_iter()
            .find(|r| r.id == next)
            .unwrap();
        let context = history(&conn, &task).unwrap().unwrap();
        assert!(context.contains("confirmed root"));
        assert!(context.contains("appended note"));
        assert!(!context.contains("not shared"));
    }

    #[test]
    fn commands_are_exclusive_final_and_not_meaningful_inside_examples_or_thoughts() {
        let (_file, mut conn) = fixture();
        let example = format!("> {ASK}\n```json\n{PLAN}\n```\n    {ASK}");
        for invalid in [
            example.clone(),
            format!("{ASK}\n{PLAN}"),
            format!("{ASK}\ntail"),
            format!("!delegate @B\n{PLAN}"),
            format!("!version {{\"name\":\"next\",\"reason\":\"no\"}}\n{ASK}"),
            crate::message_content::apply_channel_delta("", "thinking", ASK, false),
            crate::message_content::apply_channel_delta("", "artifact", PLAN, false),
            ASK.replace("支持哪些平台？", " "),
            PLAN.replace("双击", ""),
        ] {
            let id = send(&mut conn, "build");
            finish(&mut conn, &id, &invalid);
            assert!(view(&conn, "v").unwrap().is_none(), "{invalid}");
        }
        assert_eq!(db::get_runs(&conn, "g").unwrap().len(), 9);
        assert!(crate::workflow::suggestions::latest(&conn, "g")
            .unwrap()
            .is_none());
        assert_eq!(handoff::visible_text(&example), example);
        assert_eq!(handoff::visible_text(ASK), "支持哪些平台？");
        assert_eq!(
            handoff::visible_text(&format!("!review @B\n{ASK}")),
            "支持哪些平台？"
        );
        assert_eq!(handoff::visible_text(&format!("body\n{ASK}")), "body");
        assert!(handoff::visible_text(PLAN).contains("初稿"));
    }
}
