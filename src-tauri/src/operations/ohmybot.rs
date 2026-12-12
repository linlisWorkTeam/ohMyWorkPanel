//! Instance-level control plane for the opt-in local lab. Never turn bridge
//! credentials into a WorkPanel login or the manager into a runnable member.
use crate::{
    auth,
    db::{self, id, now},
    release_drain, scheduler,
    web::AppState,
};
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Path, State},
    http::{Request, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
    Extension, Json, Router,
};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use subtle::ConstantTimeEq;
use uuid::Uuid;

const OWNER: &str = "seed-user-root";
const DOT: &str = "dot:local";
const BOT: &str = "ohmybot.profile.v1";
const FORBIDDEN: StatusCode = StatusCode::FORBIDDEN;
const BAD: StatusCode = StatusCode::BAD_REQUEST;
type Result<T> = std::result::Result<T, StatusCode>;
type Reply = Result<Json<Value>>;
fn internal(_: impl std::fmt::Display) -> StatusCode {
    StatusCode::INTERNAL_SERVER_ERROR
}

pub(crate) fn is_lab(path: &std::path::Path) -> bool {
    path.file_name().is_some_and(|s| s == "ohmybot-lab.sqlite3")
}

#[derive(Clone, Copy)]
struct Actor(&'static str);

async fn authorize(
    State((state, token)): State<(Arc<AppState>, Arc<String>)>,
    mut request: Request<Body>,
    next: Next,
) -> Result<Response> {
    let unauthorized = StatusCode::UNAUTHORIZED;
    let bearer = request
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or(unauthorized)?;
    let actor = if bool::from(token.as_bytes().ct_eq(bearer.as_bytes())) {
        Actor(DOT)
    } else {
        let claims = auth::validate_jwt(bearer).map_err(|_| unauthorized)?;
        if claims.sub != OWNER {
            return Err(FORBIDDEN);
        }
        Actor(OWNER)
    };
    let conn = db::open_db(&state.db_path).map_err(internal)?;
    db::require_admin(&conn, OWNER).map_err(|_| FORBIDDEN)?;
    drop(conn);
    request.extensions_mut().insert(actor);
    Ok(next.run(request).await)
}

pub(crate) fn routes(state: Arc<AppState>, token: String) -> Router<Arc<AppState>> {
    assert!(is_lab(&state.db_path));
    let mut conn = db::open_db(&state.db_path).expect("lab db");
    initialize(&mut conn).expect("initialize ohMyBot");
    Router::new()
        .route("/api/ohmybot", get(profile).put(configure))
        .route("/api/ohmybot/groups", post(create))
        .route("/api/ohmybot/groups/{id}/probe", post(probe))
        .route("/api/ohmybot/groups/{id}/cases", post(submit_case))
        .route("/api/ohmybot/groups/{id}/evaluations", post(evaluate))
        .route("/api/ohmybot/groups/{id}/receipts/{request}", get(receipt))
        .layer(DefaultBodyLimit::max(8192))
        .route_layer(middleware::from_fn_with_state(
            (state, Arc::new(token)),
            authorize,
        ))
}

fn initialize(conn: &mut Connection) -> Result<()> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(internal)?;
    if db::get_setting_str(&tx, BOT).map_err(internal)?.is_none() {
        db::set_setting_str(&tx,BOT,&json!({"botId":id(),"displayName":"ohMyBot","avatar":"🤖","persona":"跨群协调与本机评测管理"}).to_string()).map_err(internal)?;
    }
    // Single-process lab: never revive or silently retry a previous attempt.
    let pending=tx.prepare("SELECT id FROM task_runs WHERE group_id GLOB 'lab:*' AND status IN ('queued','running')").map_err(internal)?
        .query_map([],|r|r.get::<_,String>(0)).map_err(internal)?.collect::<rusqlite::Result<Vec<_>>>().map_err(internal)?;
    for run in pending {
        tx.execute("UPDATE task_runs SET status='failed',phase='failed',completed_at=?1,error_message='lab interrupted' WHERE id=?2",params![now(),run]).map_err(internal)?;
        tx.execute(
            "UPDATE messages SET status='failed' WHERE parent_run_id=?1 AND status='streaming'",
            [&run],
        )
        .map_err(internal)?;
        db::insert_run_event(&tx, &run, "failed", "lab interrupted").map_err(internal)?;
    }
    tx.commit().map_err(internal)
}

fn data(conn: &Connection, key: &str) -> Result<Option<Value>> {
    db::get_setting_str(conn, key)
        .map_err(internal)?
        .map(|s| serde_json::from_str(&s).map_err(internal))
        .transpose()
}

fn identity(conn: &Connection) -> Result<Value> {
    data(conn, BOT)?.ok_or(StatusCode::INTERNAL_SERVER_ERROR)
}

// Recheck the owner and mock executor every time, including on replay/readback.
fn groups(conn: &Connection) -> Result<Vec<Value>> {
    let mut stmt=conn.prepare("SELECT g.id,g.name FROM groups g
        JOIN members o ON o.group_id=g.id AND o.id=g.owner_member_id AND o.kind='user' AND o.auth_user_id=?1 AND o.is_active=1 AND o.roster_hidden=0
        JOIN members a ON a.group_id=g.id AND a.id='eval:'||g.id AND a.kind='agent' AND a.is_active=1
        JOIN agent_profiles p ON p.member_id=a.id AND p.adapter='mock' AND p.system_locked=0
        WHERE g.id GLOB 'lab:*' AND g.archived=0 AND g.is_system=0 AND g.admin_member_id IS NULL
        ORDER BY g.created_at,g.id").map_err(internal)?;
    let rows = stmt
        .query_map([OWNER], |r| {
            Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?}))
        })
        .map_err(internal)?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(internal)
}

fn scope(conn: &Connection, gid: &str) -> Result<()> {
    if groups(conn)?.iter().any(|g| g["id"] == gid) {
        Ok(())
    } else {
        Err(FORBIDDEN)
    }
}
fn overview(conn: &Connection, actor: Actor) -> Reply {
    let mut bot = identity(conn)?;
    bot["groups"] = json!(groups(conn)?);
    bot["actorId"] = json!(actor.0);
    Ok(Json(bot))
}
async fn profile(State(state): State<Arc<AppState>>, Extension(actor): Extension<Actor>) -> Reply {
    overview(&db::open_db(&state.db_path).map_err(internal)?, actor)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Settings {
    display_name: String,
    avatar: String,
    persona: String,
}

fn label(value: &str, max: usize) -> Result<&str> {
    let text = value.trim();
    if text.is_empty() || text.chars().count() > max || text.chars().any(char::is_control) {
        return Err(BAD);
    }
    Ok(text)
}

async fn configure(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<Actor>,
    Json(input): Json<Settings>,
) -> Reply {
    if actor.0 != OWNER {
        return Err(FORBIDDEN);
    }
    if input.persona.chars().count() > 1000 {
        return Err(BAD);
    }
    let mut conn = db::open_db(&state.db_path).map_err(internal)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(internal)?;
    let mut bot = identity(&tx)?;
    bot["displayName"] = json!(label(&input.display_name, 40)?);
    bot["avatar"] = json!(label(&input.avatar, 8)?);
    bot["persona"] = json!(input.persona.trim());
    db::set_setting_str(&tx, BOT, &bot.to_string()).map_err(internal)?;
    let saved = overview(&tx, actor)?;
    tx.commit().map_err(internal)?;
    Ok(saved)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Create {
    request_id: String,
    name: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Probe {
    request_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Eval {
    request_id: String,
    fixture: String,
}

async fn create(
    State(s): State<Arc<AppState>>,
    Extension(a): Extension<Actor>,
    Json(input): Json<Create>,
) -> Reply {
    let name = label(&input.name, 40)?;
    perform(&s, a, &input.request_id, None, "create", name)
}
async fn probe(
    State(s): State<Arc<AppState>>,
    Extension(a): Extension<Actor>,
    Path(gid): Path<String>,
    Json(input): Json<Probe>,
) -> Reply {
    perform(&s, a, &input.request_id, Some(&gid), "probe", "")
}
async fn evaluate(
    State(s): State<Arc<AppState>>,
    Extension(a): Extension<Actor>,
    Path(gid): Path<String>,
    Json(input): Json<Eval>,
) -> Reply {
    if !matches!(input.fixture.as_str(), "pass" | "fail") {
        return Err(BAD);
    }
    perform(
        &s,
        a,
        &input.request_id,
        Some(&gid),
        "evaluate",
        &input.fixture,
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SubmitCase {
    request_id: String,
    case_digest: String,
}

async fn submit_case(
    State(state): State<Arc<AppState>>,
    Extension(actor): Extension<Actor>,
    Path(gid): Path<String>,
    Json(input): Json<SubmitCase>,
) -> Reply {
    if std::env::var_os("OHMYWORKPANEL_EVAL_DIR").is_none() {
        return Err(StatusCode::NOT_FOUND);
    }
    perform(
        &state,
        actor,
        &input.request_id,
        Some(&gid),
        "case",
        &input.case_digest,
    )
}

fn key(request: &str) -> Result<String> {
    let uuid = Uuid::parse_str(request).map_err(|_| BAD)?;
    if uuid.get_version_num() != 4 || uuid.to_string() != request {
        return Err(BAD);
    }
    Ok(format!("ohmybot.request.{request}"))
}

fn perform(
    state: &AppState,
    actor: Actor,
    request: &str,
    group: Option<&str>,
    action: &str,
    arg: &str,
) -> Reply {
    let key = key(request)?;
    let mut conn = db::open_db(&state.db_path).map_err(internal)?;
    // Claim, native rows and audit receipt commit together. A concurrent
    // replay never creates another group, message or run.
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(internal)?;
    if let Some(g) = group {
        scope(&tx, g)?;
    }
    if let Some(record) = data(&tx, &key)? {
        if record["actorId"] != actor.0
            || record["action"] != action
            || record["argument"] != arg
            || group.is_some_and(|g| record["groupId"] != g)
        {
            return Err(StatusCode::CONFLICT);
        }
        scope(&tx, record["groupId"].as_str().ok_or(FORBIDDEN)?)?;
        return live(&tx, record);
    }
    if action != "probe" && release_drain::is_enabled(&tx).map_err(internal)? {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let bot = identity(&tx)?;
    let gid = group
        .map(str::to_owned)
        .unwrap_or_else(|| format!("lab:{}", id()));
    let agent = format!("eval:{gid}");
    let mut record = json!({"requestId":request,"groupId":gid,"actorId":actor.0,"botId":bot["botId"],"displayName":bot["displayName"],"createdAt":now(),"action":action,"argument":arg});
    match action {
        "create" => {
            create_group(&tx, &gid, arg, &agent)?;
            record["message"] = json!("已创建隔离评测群");
            record["groupName"] = json!(arg);
            record["agentId"] = json!(agent);
        }
        "evaluate" => {
            record["message"] = json!("已提交本地样例校验");
            record["agentId"] = json!(agent);
            enqueue(&tx, &gid, &agent, arg, &mut record)?;
        }
        "case" => {
            let spec = super::dk_eval::validate(arg, request, &gid).map_err(|_| BAD)?;
            record["message"] = json!("已提交绑定版本的评测样例");
            record["agentId"] = json!(agent);
            record["caseDigest"] = json!(arg);
            record["case"] = spec;
            enqueue(&tx, &gid, &agent, arg, &mut record)?;
        }
        "probe" => record["message"] = json!("ohMyBot 管理通道已收到测试请求"),
        _ => return Err(BAD),
    }
    db::set_setting_str(&tx, &key, &record.to_string()).map_err(internal)?;
    tx.commit().map_err(internal)?;
    if matches!(action, "evaluate" | "case") {
        scheduler::schedule_group(state.sched.clone(), gid);
    }
    live(&conn, record)
}

fn create_group(conn: &Connection, gid: &str, name: &str, agent: &str) -> Result<()> {
    let owner = id();
    let ts = now();
    conn.execute("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind,archived,is_system)
        VALUES(?1,?2,'',?3,?4,'chat',0,0)",params![gid,name,owner,ts]).map_err(internal)?;
    // The inactive origin is a foreign-key anchor for native messages, not
    // a login, executor or authority. The actual actor lives in the audit.
    conn.execute("INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,is_active,created_at,auth_user_id) VALUES
        (?1,?2,'user','Owner','#5167f6','owner',1,?3,?4),
        (?5,?2,'agent','Fixture evaluator','#17a673','本地样例校验',1,?3,NULL),
        (?6,?2,'chatbot','管理通道','#5167f6','只记录来源，不执行',0,?3,NULL)",
        params![owner,gid,ts,OWNER,agent,format!("origin:{gid}")]).map_err(internal)?;
    conn.execute("INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES(?1,'mock','unknown',?2)",params![agent,ts]).map_err(internal)?;
    Ok(())
}

fn enqueue(
    conn: &Connection,
    gid: &str,
    agent: &str,
    fixture: &str,
    record: &mut Value,
) -> Result<()> {
    let origin = format!("origin:{gid}");
    if !crate::workflow::ask_allows_agent_run(conn, gid, &origin, agent, &[agent.to_owned()], false)
        .map_err(internal)?
    {
        return Err(FORBIDDEN);
    }
    let doc = if fixture == "pass" {
        "# Local test\n## Detail"
    } else {
        "## Missing title"
    };
    let message = id();
    let task = if record["action"] == "case" {
        format!("DK 评测 · SHA256 {fixture}")
    } else {
        format!("ohMyBot · 本机样例检查：应有一个一级标题。\n{doc}")
    };
    conn.execute("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES(?1,?2,?3,?4,'completed',?5)",params![message,gid,origin,task,now()]).map_err(internal)?;
    let run = db::create_task_run(conn, gid, &message, agent, None, 0).map_err(internal)?;
    record["runId"] = json!(run);
    record["rootMessageId"] = json!(message);
    db::insert_run_event(conn, &run, "ohmybot_request", &record.to_string()).map_err(internal)?;
    Ok(())
}

async fn receipt(
    State(s): State<Arc<AppState>>,
    Extension(actor): Extension<Actor>,
    Path((gid, request)): Path<(String, String)>,
) -> Reply {
    let conn = db::open_db(&s.db_path).map_err(internal)?;
    scope(&conn, &gid)?;
    let record = data(&conn, &key(&request)?)?.ok_or(StatusCode::NOT_FOUND)?;
    if record["actorId"] != actor.0 || record["groupId"] != gid {
        return Err(StatusCode::NOT_FOUND);
    }
    live(&conn, record)
}

fn live(conn: &Connection, mut record: Value) -> Reply {
    if let Some(run) = record["runId"].as_str() {
        let (status,content,error)=conn.query_row(
            "SELECT t.status,m.content,t.error_message FROM task_runs t LEFT JOIN messages m ON m.id=t.output_message_id AND m.group_id=t.group_id
             WHERE t.id=?1 AND t.group_id=?2 AND t.agent_member_id=?3 AND t.root_message_id=?4",
            params![run,record["groupId"].as_str(),record["agentId"].as_str(),record["rootMessageId"].as_str()],
            |r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,Option<String>>(2)?))
        ).map_err(internal)?;
        if record["action"] == "case" {
            let (start, end) = conn
                .query_row(
                    "SELECT started_at,completed_at FROM task_runs WHERE id=?1",
                    [run],
                    |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?)),
                )
                .map_err(internal)?;
            let metadata = data(conn, &format!("dk.result.{run}"))?;
            record["startedAt"] = json!(start);
            record["completedAt"] = json!(end);
            for field in [
                "runtime",
                "requestedModel",
                "workspaceId",
                "sourceSha256",
                "promptSha256",
                "commit",
                "taskId",
                "arm",
                "pairId",
                "knowledgeSha256",
            ] {
                record[field] = record["case"][field].clone();
            }
            if let Some(Value::Object(metrics)) = metadata {
                record.as_object_mut().ok_or(BAD)?.extend(metrics);
            } else {
                record["usage"] = Value::Null;
                record["observedModel"] = Value::Null;
            }
        }
        record["status"] = json!(status);
        record["output"] = json!(content
            .as_deref()
            .map(crate::message_content::parts_to_plain_text));
        record["error"] = json!(error);
    }
    Ok(Json(record))
}
