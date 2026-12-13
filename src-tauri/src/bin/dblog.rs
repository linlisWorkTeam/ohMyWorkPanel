//! Read-only diagnostic summaries. Do not print raw paths, event payloads,
//! user-controlled errors or unclassified legacy log text.
use ohmyworkpanel_lib::logger::{query_logs, LogQuery};
use rusqlite::{Connection, OpenFlags};
use uuid::Uuid;

fn identifier(value: &str) -> String {
    Uuid::parse_str(value)
        .map(|id| id.to_string())
        .unwrap_or_else(|_| "legacy".into())
}

fn recent(conn: &Connection, limit: i64) -> Result<(), String> {
    println!("== 最近运行事件（时间 / 运行 / 事件） ==");
    let mut stmt=conn.prepare(
        "SELECT created_at,run_id,CASE WHEN kind IN ('phase','delegated','delivery_adapter',
            'delivery_reported','personal_dispatch','context_read','monitor_model') THEN kind ELSE 'other' END
         FROM run_events ORDER BY created_at DESC LIMIT ?1"
    ).map_err(|_|"无法读取运行事件")?;
    let rows = stmt
        .query_map([limit], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|_| "无法读取运行事件")?;
    for row in rows {
        let (ts, id, kind) = row.map_err(|_| "无法解析运行事件")?;
        println!("[{ts}] {} {kind}", identifier(&id));
    }
    println!("== 最近任务（时间 / 运行 / 状态） ==");
    let mut stmt=conn.prepare(
        "SELECT created_at,id,CASE WHEN status IN ('queued','running','completed','failed','cancelled',
            'awaiting_review','paused') THEN status ELSE 'other' END FROM task_runs ORDER BY created_at DESC LIMIT ?1"
    ).map_err(|_|"无法读取任务")?;
    let rows = stmt
        .query_map([limit], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|_| "无法读取任务")?;
    for row in rows {
        let (ts, id, status) = row.map_err(|_| "无法解析任务")?;
        println!("[{ts}] {} {status}", identifier(&id));
    }
    println!("== 最近日志（时间 / 级别 / 来源 / 摘要） ==");
    let logs = query_logs(
        conn,
        &LogQuery {
            limit: Some(limit),
            offset: None,
            level: None,
            source: None,
            since: None,
        },
    )
    .map_err(|_| "无法读取平台日志")?;
    for entry in logs {
        println!(
            "[{}] {} {} {}",
            entry.created_at, entry.level, entry.source, entry.message
        );
    }
    println!("== 群、执行成员、消息和上下文摘要统计 ==");
    for (title,sql) in [
        ("群", "SELECT CASE WHEN group_kind='chat' THEN 'chat' ELSE 'project' END,COUNT(*) FROM groups GROUP BY 1"),
        ("成员", "SELECT CASE WHEN adapter IN ('codex','claude-code','opencode','cursor','openclaw','dsh','mock') THEN adapter WHEN adapter LIKE 'chatbot%' THEN 'chatbot' ELSE 'other' END,COUNT(*) FROM agent_profiles GROUP BY 1"),
        ("最近消息", "SELECT CASE WHEN status IN ('completed','streaming','failed','cancelled','pending') THEN status ELSE 'other' END,COUNT(*) FROM (SELECT status FROM messages ORDER BY created_at DESC LIMIT ?1) GROUP BY 1"),
        ("摘要", "SELECT 'chat',COUNT(*) FROM chat_context_summaries")
    ] {
        // Some older databases do not have every optional table.
        let Ok(mut stmt)=conn.prepare(sql) else {continue};
        if stmt.parameter_count()==1 {stmt.raw_bind_parameter(1,limit).map_err(|_|"无法限制条数")?;}
        let mut rows=stmt.raw_query();
        while let Some(row)=rows.next().map_err(|_|"无法读取统计")? {
            let kind:String=row.get(0).map_err(|_|"无法读取类型")?;
            let count:i64=row.get(1).map_err(|_|"无法读取数量")?;
            println!("{title} {kind} {count}");
        }
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or("用法：dblog <数据库路径> [条数]")?;
    let limit = args
        .next()
        .and_then(|n| n.to_str()?.parse::<i64>().ok())
        .unwrap_or(25)
        .clamp(1, 500);
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "无法以只读方式打开数据库")?;
    recent(&conn, limit)
}
