//! One explicit native task for a local administrator, never a queue worker.

#[cfg(test)]
mod tests;

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, Mutex},
    time::Duration,
};

use crate::{
    db::{self, AppResult},
    event_sender::EventSender,
    scheduler::{self, SchedulerState},
};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};

fn prepare(db_path: &Path, group_id: &str, agent_id: &str, prompt: &str) -> AppResult<String> {
    if prompt.trim().is_empty() || prompt.len() > 1024 * 1024 {
        return Err("任务文本为空或超过 1 MiB".into());
    }
    let mut conn = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|e| e.to_string())?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(|e| e.to_string())?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let group = db::get_group(&tx, group_id)?;
    let (adapter, model): (String, Option<String>)=tx.query_row(
        "SELECT p.adapter,p.model FROM members m JOIN agent_profiles p ON p.member_id=m.id WHERE m.id=?1 AND m.group_id=?2 AND m.kind='agent' AND m.is_active=1",
        params![agent_id,group_id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|_|"找不到该群中的活跃 Agent".to_owned())?;
    let settings = db::get_settings_from(&tx)?;
    let (running,queued,busy):(i64,i64,i64)=tx.query_row(
        "SELECT SUM(status='running'),SUM(status='queued'),SUM(status='running' AND agent_member_id=?2) FROM task_runs WHERE group_id=?1",
        params![group_id,agent_id],|r|Ok((r.get::<_,Option<i64>>(0)?.unwrap_or(0),r.get::<_,Option<i64>>(1)?.unwrap_or(0),r.get::<_,Option<i64>>(2)?.unwrap_or(0)))).map_err(|e|e.to_string())?;
    if queued > 0 || busy > 0 || running >= settings.max_concurrent_runs {
        return Err("该群有待执行队列、Agent 忙碌或已达到并发上限".into());
    }
    let root = db::id();
    let output = db::id();
    let ts = db::now();
    tx.execute("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES(?1,?2,?3,?4,'completed',?5)",params![root,group_id,group.owner_member_id,prompt,ts]).map_err(|e|e.to_string())?;
    let run = db::create_task_run(&tx, group_id, &root, agent_id, None, 0)?;
    tx.execute("INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES(?1,?2,?3,?4,'','streaming',?5)",params![output,group_id,agent_id,run,ts]).map_err(|e|e.to_string())?;
    // The queued row is never visible outside this transaction.
    tx.execute("UPDATE task_runs SET status='running',output_message_id=?1,started_at=?2,phase='starting',phase_updated_at=?2 WHERE id=?3",params![output,ts,run]).map_err(|e|e.to_string())?;
    db::insert_run_event(&tx, &run, "started", "{}")?;
    db::insert_run_event(&tx,&run,"dispatch_origin",&serde_json::json!({"origin":"local-admin-cli","adapter":adapter,"model":model,"queuePolicy":"new-task-only"}).to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(run)
}

fn state(db_path: PathBuf) -> SchedulerState {
    SchedulerState {
        db_path,
        event_sender: EventSender::LocalTask,
        cancellations: Arc::new(Mutex::new(HashMap::new())),
        scheduling_groups: Arc::new(Mutex::new(HashSet::new())),
        live_sessions: Arc::new(Mutex::new(HashMap::new())),
    }
}

fn signal_cancellation(state: &SchedulerState, run: &str) {
    if let Ok(tokens) = state.cancellations.lock() {
        if let Some(token) = tokens.get(run) {
            token.store(true, Ordering::SeqCst);
        }
    }
}

pub async fn run_cli() -> AppResult<()> {
    let mut values = HashMap::new();
    let mut args = std::env::args().skip(1);
    while let Some(key) = args.next() {
        if !matches!(
            key.as_str(),
            "--db" | "--group" | "--agent" | "--prompt-file"
        ) || values.contains_key(&key)
        {
            return Err(
                "用法：ohmyworkpanel-local-task --db PATH --group ID --agent ID --prompt-file PATH"
                    .into(),
            );
        }
        values.insert(key, args.next().ok_or("参数缺少值")?);
    }
    let get = |key: &str| {
        values
            .get(key)
            .cloned()
            .ok_or_else(|| format!("缺少参数 {key}"))
    };
    let db_path = PathBuf::from(get("--db")?);
    let prompt = std::fs::read_to_string(get("--prompt-file")?).map_err(|e| e.to_string())?;
    let run = prepare(&db_path, &get("--group")?, &get("--agent")?, &prompt)?;
    crate::reload_cli_adapter_manifests();
    let state = state(db_path.clone());
    println!(
        "{}",
        serde_json::json!({"runId":run,"status":"running","origin":"local-admin-cli"})
    );
    let mut execution = Box::pin(scheduler::execute_run(state.clone(), run.clone()));
    let mut interval = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            biased;
            _=&mut execution=>break,
            signal=tokio::signal::ctrl_c()=> {
                signal.map_err(|e|e.to_string())?;
                if let Ok(conn)=db::open_db(&db_path) { let _=db::cancel_run(&conn,&run); }
                signal_cancellation(&state,&run);
            },
            _=interval.tick()=> {
                if let Ok(conn)=db::open_db(&db_path) {
                    let cancelled=conn.query_row("SELECT status='cancelled' FROM task_runs WHERE id=?1",[&run],|r|r.get::<_,bool>(0)).unwrap_or(false);
                    if cancelled { signal_cancellation(&state,&run); }
                }
            }
        }
    }
    let conn = db::open_db(&db_path)?;
    let (status, output, error): (String, Option<String>, Option<String>) = conn
        .query_row(
            "SELECT status,output_message_id,error_message FROM task_runs WHERE id=?1",
            [&run],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?;
    let content: String = conn
        .query_row("SELECT content FROM messages WHERE id=?1", [&output], |r| {
            r.get(0)
        })
        .unwrap_or_default();
    println!(
        "{}",
        serde_json::json!({"runId":run,"status":status,"outputMessageId":output,"finalText":crate::message_content::extract_channel_text(&content,"final"),"error":error})
    );
    if status == "completed" {
        Ok(())
    } else {
        Err(format!("任务终态：{status}"))
    }
}
