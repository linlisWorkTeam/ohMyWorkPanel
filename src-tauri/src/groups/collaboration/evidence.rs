//! One bounded local projection. Neither shared files nor provider sessions
//! have the group-level access and provenance required here.
use crate::{db::AppResult, message_content::extract_channel_text};
use rusqlite::Connection;

const CONVERSATION:&str="
    SELECT m.content FROM messages m
    JOIN members a ON a.id=m.sender_member_id AND a.group_id=m.group_id
    WHERE m.group_id=?1 AND a.roster_hidden=0 AND a.is_active=1
      AND m.status='completed' AND length(m.content)<=16384 AND (
       (a.kind='user' AND m.parent_run_id IS NULL AND NOT EXISTS(
         SELECT 1 FROM task_runs t JOIN run_events e ON e.run_id=t.id
         WHERE t.group_id=m.group_id AND t.root_message_id=m.id AND e.kind IN ('collab_request','goal_round')))
       OR (a.kind IN ('agent','chatbot') AND EXISTS(
         SELECT 1 FROM task_runs t JOIN messages root ON root.id=t.root_message_id AND root.group_id=t.group_id
          JOIN members u ON u.id=root.sender_member_id AND u.group_id=t.group_id
         WHERE t.id=m.parent_run_id AND t.output_message_id=m.id AND t.agent_member_id=a.id
           AND t.group_id=m.group_id AND t.status='completed' AND t.parent_run_id IS NULL
           AND COALESCE(t.review_status,'') IN ('','approved')
           AND root.status='completed' AND root.parent_run_id IS NULL
           AND u.kind='user' AND u.is_active=1 AND u.roster_hidden=0
           AND EXISTS (SELECT 1 FROM run_events WHERE run_id=t.id AND kind='user_dispatch')
           AND NOT EXISTS (SELECT 1 FROM run_events WHERE run_id=t.id AND kind IN
               ('collab_sent','collab_request','collab_result','git_request','wave_step','version_precheck'))
       )))
    ORDER BY m.created_at DESC,m.rowid DESC LIMIT 24";

// save_experience mirrors these entries to disk. Use only the group's database
// rows; explicit memory entries remain separate from general experience.
const KNOWLEDGE:&str="
    SELECT x.title||' '||x.content FROM experiences x
    WHERE x.group_id=?1 AND length(x.title)+length(x.content)<=8192
      AND EXISTS(SELECT 1 FROM members m WHERE m.group_id=x.group_id AND m.roster_hidden=0 AND m.is_active=1
          AND (m.id=x.source_member_id OR (m.kind='user' AND m.auth_user_id=x.source_member_id)))
      AND (lower(x.tags) LIKE '%memory%' OR x.tags LIKE '%记忆%')=?2
      AND lower(x.tags) NOT LIKE '%private%' AND x.tags NOT LIKE '%私有%'
    ORDER BY x.updated_at DESC,x.rowid DESC LIMIT 24";

const ROADMAP: &str = "
    SELECT line FROM (
        SELECT title||' '||status AS line,created_at AS ts,rowid AS pos
        FROM roadmap_items WHERE group_id=?1 AND length(title)<=512
        UNION ALL
        SELECT w.title||' '||w.status,w.updated_at,w.rowid
        FROM waves w JOIN project_versions v ON v.group_id=w.group_id AND v.id=w.version_id
        WHERE w.group_id=?1 AND length(w.title)<=512
    ) ORDER BY ts DESC,pos DESC,line LIMIT 24";
const VERSION: &str = "
    SELECT name||' '||status||' '||one_liner FROM project_versions
    WHERE group_id=?1 AND length(name)+length(one_liner)<=2048
    ORDER BY updated_at DESC,rowid DESC LIMIT 24";
const TASKS:&str="
    SELECT t.title||CASE t.done WHEN 1 THEN ' 已完成' ELSE ' 待完成' END
    FROM feature_tasks t JOIN features f ON f.id=t.feature_id
    WHERE f.group_id=?1 AND length(t.title)<=512 AND (
        f.assignee_member_id IS NULL OR EXISTS(SELECT 1 FROM members m WHERE m.id=f.assignee_member_id
         AND m.group_id=f.group_id AND m.is_active=1 AND m.roster_hidden=0))
    ORDER BY t.created_at DESC,t.rowid DESC LIMIT 24";

fn snippet(text: &str) -> Option<String> {
    let raw = text.trim();
    if raw.is_empty()
        || raw.starts_with(['{', '[', '/', '!', '>', '<'])
        || raw.contains(['\\', '/', '\0', '\u{202e}'])
    {
        return None;
    }
    let lower = raw.to_lowercase();
    if [
        "authorization",
        "bearer ",
        "password",
        "secret",
        "token",
        "credential",
        "cookie",
        "session",
        "api key",
        "api_key",
        "api-key",
        "apikey",
        "private key",
        "ssh-",
        "sk-",
        "ghp_",
        "github_pat_",
        "密码",
        "密钥",
        "令牌",
        "会话标识",
        "系统提示",
        "system prompt",
        "system:",
        "diff --",
        "@@ ",
        "\x60\x60\x60",
        "--- ",
        "+++ ",
    ]
    .iter()
    .any(|key| lower.contains(key))
        || raw.lines().any(|line| line.trim_start().starts_with('!'))
    {
        return None;
    }
    let mut words = vec![];
    for word in raw.split_whitespace() {
        if word.starts_with('@') {
            continue;
        }
        if word.contains('@')
            || word.chars().any(char::is_control)
            || word
                .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-'))
                .any(|s| s.len() >= 32)
        {
            return None;
        }
        words.push(word);
    }
    let text = words.join(" ");
    if text.is_empty() {
        return None;
    }
    let mut result: String = text.chars().take(220).collect();
    if result.len() != text.len() {
        result.pop(); // The ellipsis counts towards the 220-character limit.
        result.push('…');
    }
    Some(result)
}

pub(super) fn project(c: &Connection, group: &str, scope: &str) -> AppResult<String> {
    let sql = match scope {
        "conversation" => CONVERSATION,
        "experience" | "memory" => KNOWLEDGE,
        "roadmap" => ROADMAP,
        "version" => VERSION,
        "tasks" => TASKS,
        _ => return Err("不支持该协作范围。".into()),
    };
    let mut stmt = c.prepare(sql).map_err(|e| e.to_string())?;
    let mut rows = if sql == KNOWLEDGE {
        stmt.query(rusqlite::params![group, scope == "memory"])
    } else {
        stmt.query([group])
    }
    .map_err(|e| e.to_string())?;
    let mut parts = vec![];
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let raw: String = row.get(0).map_err(|e| e.to_string())?;
        let text = if scope == "conversation" {
            extract_channel_text(&raw, "final")
        } else {
            raw
        };
        if let Some(part) = snippet(&text) {
            parts.push(part);
            if parts.len() == 6 {
                break;
            }
        }
    }
    if parts.is_empty() {
        return Ok("未找到可供判断的公开条目。".into());
    }
    Ok(parts.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    #[test]
    fn projection_is_scoped_and_omits_secrets_private_state_and_unreviewed_results() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.sqlite3");
        db::init_db(&path).unwrap();
        let c = db::open_db(&path).unwrap();
        c.execute_batch("
        INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at) VALUES
          ('g','here','shared','u','a',1),('h','else','shared','v',NULL,1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,roster_hidden,created_at) VALUES
          ('u','g','user','hidden-name','','private-role',0,1),('a','g','agent','A','','',0,1),
          ('z','g','user','Z','','',1,1),('v','h','user','other','','',0,1);
        INSERT INTO messages(id,group_id,sender_member_id,parent_run_id,content,status,created_at) VALUES
          ('m','g','u',NULL,'conversation-signal','completed',1),
          ('m2','g','a','r','authorised-final','completed',2),
          ('bad','g','a','bad-run','private-review','completed',3),
          ('hidden','g','z',NULL,'private-user','completed',4),
          ('other','h','v',NULL,'private-group','completed',5),
          ('key','g','u',NULL,'Authorization: Bearer private-token','completed',6),
          ('path','g','u',NULL,'/home/private-file','completed',7),
          ('delta','g','u',NULL,'diff --git private-diff','completed',8),
          ('notice','g','u',NULL,'private-request','completed',9);
        INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,status,output_message_id,review_status,created_at) VALUES
          ('r','g','m','a','completed','m2','approved',1),('bad-run','g','m','a','completed','bad','pending',1),
          ('cross','g','notice','a','queued',NULL,NULL,1);
        INSERT INTO experiences(id,group_id,source_member_id,title,content,tags,created_at,updated_at) VALUES
          ('e','g','a','experience-signal','summary','',1,1),
          ('e2','g','u','memory-signal','important','memory',2,2),
          ('e3','g','z','private-entry','filtered','',3,3),
          ('e4','h','v','private-group','filtered','',4,4);
        INSERT INTO roadmap_items(id,group_id,title,created_at) VALUES ('road','g','roadmap-signal',1),('other','h','private-roadmap',2);
        INSERT INTO project_versions(id,group_id,name,kind,status,created_at,updated_at) VALUES ('v','g','version-signal','draft','planning',1,1),('other','h','private-version','draft','planning',2,2);
        INSERT INTO features(id,group_id,title,created_at,updated_at) VALUES ('f','g','feature',1,1),('other','h','else',2,2);
        INSERT INTO feature_tasks(id,feature_id,title,created_at) VALUES ('t','f','tasks-signal',1),('other','other','private-task',2);
        ").unwrap();
        for (id, kind) in [
            ("r", "user_dispatch"),
            ("bad-run", "user_dispatch"),
            ("cross", "collab_request"),
        ] {
            db::insert_run_event(&c, id, kind, "{}").unwrap();
        }
        let answer =
            crate::message_content::apply_channel_delta("", "thinking", "private-chain", false);
        let answer = crate::message_content::apply_channel_delta(
            &answer,
            "final",
            "authorised-final",
            false,
        );
        c.execute("UPDATE messages SET content=?1 WHERE id='m2'", [answer])
            .unwrap();
        let scopes = [
            "conversation",
            "experience",
            "memory",
            "roadmap",
            "version",
            "tasks",
        ];
        for scope in scopes {
            let output = project(&c, "g", scope).unwrap();
            assert!(
                output.contains(&format!("{scope}-signal")),
                "{scope}: {output}"
            );
            assert!(
                !output.contains("private-") && !output.contains("hidden-name"),
                "{scope}: {output}"
            );
            for other in scopes {
                if other != scope {
                    assert!(
                        !output.contains(&format!("{other}-signal")),
                        "{scope}: {output}"
                    );
                }
            }
            if scope == "conversation" {
                assert!(output.contains("authorised-final"));
            }
        }
        assert!(project(&c, "g", "all").is_err());
        for n in 0..10 {
            c.execute("INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at) VALUES (?1,'g','u',?2,'completed',99)",rusqlite::params![n.to_string(),"长".repeat(500)]).unwrap();
        }
        let out = project(&c, "g", "conversation").unwrap();
        assert_eq!(out.lines().count(), 6);
        assert!(out
            .lines()
            .all(|s| s.chars().count() == 220 && s.ends_with('…')));
        let exact = "🟢".repeat(220);
        assert_eq!(snippet(&exact), Some(exact));
    }
}
