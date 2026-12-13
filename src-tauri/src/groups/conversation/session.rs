//! A session is trusted only for the same member, version and CLI installation.
//! Settings hold the opaque handle. Run events hold only its one-way receipt
//! and the public outcome. Neither an old profile nor a copied setting is proof.
use super::{db, version, AppResult, TaskRun};
use crate::{
    adapters,
    models::{Group, Member},
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::path::Path;

fn hash(value: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(value))
}

fn prefix(group: &str) -> String {
    format!("cli.v3.{}.", hash(group))
}

fn member_key(group: &str, member: &str) -> String {
    format!("{}{}.", prefix(group), hash(member))
}

fn remove(c: &Connection, prefix: &str) -> AppResult<()> {
    // Retire the issuing receipt as well as its cache entry. Restoring an
    // obsolete settings backup must not resurrect a rejected handle.
    let mut remove = c
        .prepare("DELETE FROM app_settings WHERE key GLOB ?1 RETURNING key,value")
        .map_err(|e| e.to_string())?;
    let slots = remove
        .query_map([format!("{prefix}*")], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for (slot, value) in slots {
        let Ok((source, _)) = serde_json::from_str::<(String, String)>(&value) else {
            continue;
        };
        let issued:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1
            AND kind='cli_session_bound' AND CASE WHEN json_valid(payload) THEN json_extract(payload,'$.slot')=?2 END)",
            params![source,slot],|r|r.get(0)).map_err(|e|e.to_string())?;
        if issued {
            db::insert_run_event(c, &source, "cli_session_retired", "{}")?;
        }
    }
    Ok(())
}

pub(crate) fn forget_group(c: &Connection, group: &str) -> AppResult<()> {
    let current = prefix(group);
    remove(c, &current)?;
    // v2 could also cache rules next to the handle. Use the serialized
    // group boundary and compare literally, even for ids containing glob syntax.
    let legacy = legacy_prefix(group);
    c.execute("DELETE FROM app_settings WHERE instr(key,?1)=1", [&legacy])
        .map_err(|e| e.to_string())?;
    let left: bool = c
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM app_settings WHERE instr(key,?1)=1 OR instr(key,?2)=1)",
            params![current, legacy],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if left {
        return Err("未能清除旧工作区的 CLI 会话。".into());
    }
    Ok(())
}

pub(crate) fn legacy_prefix(group: &str) -> String {
    format!("conversation.users.v2.session.[{},", json!(group))
}

/// The caller owns the transaction that updates or removes the member.
pub(crate) fn forget_member(c: &Connection, group: &str, member: &str) -> AppResult<()> {
    const FAILED: &str = "未能清除该成员的旧 CLI 会话。";
    // v3 uses fixed-length hashes. For v2 the closing JSON quote is part of
    // the boundary, and metacharacters in either id must be compared literally.
    let current = format!("{}*", member_key(group, member));
    let legacy = format!("{}{}", legacy_prefix(group), json!(member));
    const CACHE: &str = "key GLOB ?1 OR
        (key GLOB 'conversation.users.v2.session.*' AND instr(key,?2)=1)";
    c.execute(
        &format!("DELETE FROM app_settings WHERE {CACHE}"),
        params![current, legacy],
    )
    .map_err(|e| e.to_string())?;

    // A missing, damaged or restored slot cannot identify every issuing run.
    // Retire the still-valid receipts by their actual group and worker instead.
    let mut live = c.prepare_cached(
        "SELECT run_id FROM run_events
         WHERE kind IN ('cli_session_bound','cli_session_retired')
           AND run_id IN (SELECT id FROM task_runs WHERE group_id=?1 AND agent_member_id=?2)
         GROUP BY run_id HAVING MAX(kind='cli_session_bound') AND NOT MAX(kind='cli_session_retired')"
    ).map_err(|e| e.to_string())?;
    let sources = live
        .query_map([group, member], |r| r.get::<_, String>(0))
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|e| e.to_string())?;
    for id in &sources {
        db::insert_run_event(c, id, "cli_session_retired", "{}")?;
    }

    // SQL success includes RAISE(IGNORE). Check both effects before commit.
    let cached: bool = c
        .query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM app_settings WHERE {CACHE})"),
            params![current, legacy],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if cached || (!sources.is_empty() && live.exists([group, member]).map_err(|e| e.to_string())?) {
        return Err(FAILED.into());
    }
    Ok(())
}

fn profile(group: &Group, member: &Member) -> String {
    hash(
        json!([
            group.id,
            group.workspace_path,
            member.id,
            member.created_at,
            member.adapter,
            member.executable_path,
            member.workspace_path
        ])
        .to_string(),
    )
}

/// Only persistent desktop directories can carry CLI history. Runner HOME,
/// guide folders and cross-group scratch directories are deliberately ephemeral.
pub(crate) fn installation(
    directory: &Path,
    executable: &Path,
    spec: &adapters::manifest::SpawnSpec,
) -> Option<String> {
    use adapters::manifest::SpawnSpec;
    if !directory.is_absolute() || !executable.is_absolute() {
        return None;
    }
    let adapter = match spec {
        SpawnSpec::Builtin(k) => json!(["builtin", k.as_str()]),
        SpawnSpec::Manifest(m) => json!([
            "manifest",
            m.id,
            m.args,
            m.stream,
            m.resume_flag,
            m.model_flag
        ]),
    };
    let cwd = directory.canonicalize().ok()?;
    let executable = executable.canonicalize().ok()?;
    if !cwd.is_dir() || cwd.parent().is_none() || !executable.is_file() {
        return None;
    }
    Some(hash(
        json!([cwd.to_str()?, executable.to_str()?, adapter]).to_string(),
    ))
}

pub(crate) fn report(c: &Connection, r: &TaskRun, state: &str) -> AppResult<()> {
    db::insert_run_event(
        c,
        &r.id,
        "cli_session",
        &json!({"state":state,"outputMessageId":r.output_message_id}).to_string(),
    )
}

#[derive(PartialEq)]
struct Scope {
    member: String,
    slot: String,
    adapter: String,
    profile: String,
    rules: String,
}

fn scope(c: &Connection, run: &TaskRun) -> AppResult<Option<Scope>> {
    let active:bool=c.query_row(
        "SELECT EXISTS(SELECT 1 FROM task_runs t
           JOIN messages m ON m.id=t.root_message_id AND m.group_id=t.group_id
           JOIN members u ON u.group_id=t.group_id AND u.id=m.sender_member_id
           JOIN members a ON a.id=t.agent_member_id AND a.group_id=t.group_id
           JOIN groups g ON g.id=t.group_id
           WHERE t.id=?1 AND t.agent_member_id=?2 AND t.group_id=?3 AND t.root_message_id=?4
             AND t.status='running' AND t.output_message_id=?5 AND t.depth=0 AND t.parent_run_id IS NULL
             AND g.archived=0 AND a.kind='agent' AND a.is_active=1 AND a.roster_hidden=0
             AND u.kind='user' AND u.is_active=1 AND u.roster_hidden=0 AND m.parent_run_id IS NULL
             AND m.status='completed' AND (g.group_kind='chat' OR EXISTS(
                SELECT 1 FROM run_events WHERE run_id=t.id AND kind='user_dispatch'))
             AND NOT EXISTS (SELECT 1 FROM run_events WHERE run_id=t.id AND kind IN
              ('review_request','review_decision','review_rework','goal_round','handoff_received',
               'delegated','delegation_summary','collab_request','collab_result','wave_step','version_precheck')))",
        params![run.id,run.agent_member_id,run.group_id,run.root_message_id,run.output_message_id],|r|r.get(0)
    ).map_err(|e|e.to_string())?;
    if !active {
        return Ok(None);
    }
    let member = member_key(&run.group_id, &run.agent_member_id);
    let version = version(c, &run.group_id, &run.id)?;
    let g = db::get_group(c, &run.group_id)?;
    let a = db::get_member(c, &run.agent_member_id)?;
    let Some(adapter) = a.adapter.clone() else {
        return Ok(None);
    };
    let slot = format!("{member}{}", hash(json!(version).to_string()));
    Ok(Some(Scope {
        member,
        slot,
        adapter,
        profile: profile(&g, &a),
        rules: hash(crate::groups::rules::prompt(c, run)?),
    }))
}

pub(crate) struct Session {
    scope: Scope,
    epoch: String,
    pub(crate) id: Option<String>,
    rebuilt: bool,
    run: String,
}

fn write(c: &Connection) -> AppResult<Transaction<'_>> {
    Transaction::new_unchecked(c, TransactionBehavior::Immediate).map_err(|e| e.to_string())
}

impl Session {
    pub(crate) fn open(
        c: &Connection,
        r: &TaskRun,
        g: &Group,
        a: &Member,
        installation: &str,
    ) -> AppResult<Option<Self>> {
        let tx = write(c)?;
        let Some(scope) = scope(&tx, r)? else {
            return Ok(None);
        };
        if scope.profile != profile(g, a) {
            return Err("执行配置已变化，请重新发起任务。".into());
        }
        let fingerprint = hash(json!([scope.profile, installation]).to_string());
        // A change of configured or resolved CLI identity invalidates every
        // version. Reverting a path must never bring back an older generation.
        let epoch = match db::get_setting_str(&tx, &scope.member)? {
            Some(old) if old.starts_with(&fingerprint) => old,
            _ => {
                remove(&tx, &scope.member)?;
                let epoch = format!("{fingerprint}.{}", db::id());
                db::set_setting_str(&tx, &scope.member, &epoch)?;
                epoch
            }
        };
        let mut session = Self {
            scope,
            epoch,
            id: None,
            rebuilt: false,
            run: r.id.clone(),
        };
        session.id = session.read(&tx, r)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(Some(session))
    }

    fn proof(&self, source: &str, id: &str) -> String {
        hash(json!([self.scope.slot, self.epoch, self.scope.rules, source, id]).to_string())
    }

    fn read(&self, c: &Connection, r: &TaskRun) -> AppResult<Option<String>> {
        let Some(raw) = db::get_setting_str(c, &self.scope.slot)? else {
            return Ok(None);
        };
        let Ok((source, id)) = serde_json::from_str::<(String, String)>(&raw) else {
            return Ok(None);
        };
        if !adapters::valid_session_id(&self.scope.adapter, &id) {
            return Ok(None);
        }
        let verified:bool=c.query_row(
            "SELECT EXISTS(SELECT 1 FROM run_events e JOIN task_runs t ON t.id=e.run_id
            WHERE e.run_id=?1 AND t.agent_member_id=?2 AND t.group_id=?3 AND t.status='completed'
             AND (t.review_status IS NULL OR t.review_status='approved') AND e.kind='cli_session_bound'
             AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=t.id AND kind='cli_session_retired')
             AND CASE WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.proof')=?4 END)",
            params![source,r.agent_member_id,r.group_id,self.proof(&source,&id)],|r|r.get(0)
        ).map_err(|e|e.to_string())?;
        Ok(verified.then_some(id))
    }

    fn current(&self, c: &Connection, r: &TaskRun) -> AppResult<bool> {
        Ok(self.run == r.id
            && scope(c, r)?.as_ref() == Some(&self.scope)
            && db::get_setting_str(c, &self.scope.member)?.as_ref() == Some(&self.epoch))
    }

    /// Called once, only after a structured no-output session-missing failure.
    pub(crate) fn invalidate(&mut self, c: &Connection, r: &TaskRun) -> AppResult<bool> {
        let tx = write(c)?;
        if self.id.is_none() || !self.current(&tx, r)? || self.read(&tx, r)? != self.id {
            return Ok(false);
        }
        remove(&tx, &self.scope.slot)?;
        tx.commit().map_err(|e| e.to_string())?;
        self.id = None;
        self.rebuilt = true;
        Ok(true)
    }

    pub(crate) fn save(self, c: &Connection, r: &TaskRun, captured: Option<&str>) -> AppResult<()> {
        let tx = write(c)?;
        if !self.current(&tx, r)? {
            return Ok(());
        }
        let text:Option<String>=tx.query_row("SELECT content FROM messages WHERE id=?1 AND parent_run_id=?2 AND status='streaming'",
              params![r.output_message_id,r.id],|row|row.get(0)).optional().map_err(|e|e.to_string())?;
        let Some(text) = text else { return Ok(()) };
        let output = crate::message_content::extract_channel_text(&text, "final");
        let private = crate::groups::handoff::command_lines(&output, "!")
            .filter_map(|(_, s)| s)
            .any(|s| {
                ["handoff ", "delegate @", "collab ", "collab-result "]
                    .iter()
                    .any(|p| s.starts_with(p))
            });
        let state = if private {
            "isolated"
        } else if let Some(id) =
            captured.filter(|id| adapters::valid_session_id(&self.scope.adapter, id))
        {
            if self.store(&tx, r, id)? {
                if self.rebuilt {
                    "rebuilt"
                } else if self.id.is_some() {
                    "resumed"
                } else {
                    "new"
                }
            } else {
                "unavailable"
            }
        } else {
            "unavailable"
        };
        // If an ordinary turn unexpectedly emitted a handoff, its CLI has
        // already appended that turn. Retire only the resumed slot. An
        // independent incoming handoff never acquired a slot to retire.
        if state == "unavailable" || (private && self.id.is_some()) {
            remove(&tx, &self.scope.slot)?;
        }
        report(&tx, r, state)?;
        tx.commit().map_err(|e| e.to_string())
    }

    fn store(&self, c: &Connection, r: &TaskRun, id: &str) -> AppResult<bool> {
        let key = hash(json!([self.scope.adapter, id]).to_string());
        if let Some(previous) = &self.id {
            if previous != id || self.read(c, r)? != self.id {
                return Ok(false);
            }
        } else {
            // A CLI that echoes a previous session on a supposedly fresh
            // start must not graft it onto a different version or member.
            let used: bool = c
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM run_events WHERE kind='cli_session_bound'
                AND CASE WHEN json_valid(payload) THEN json_extract(payload,'$.key')=?1 END)",
                    [&key],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            if used {
                return Ok(false);
            }
        }
        remove(c, &self.scope.slot)?;
        let receipt = json!({"key":key,"slot":self.scope.slot,"proof":self.proof(&r.id,id)});
        db::insert_run_event(c, &r.id, "cli_session_bound", &receipt.to_string())?;
        db::set_setting_str(c, &self.scope.slot, &json!([r.id, id]).to_string())?;
        Ok(true)
    }
}

#[cfg(test)]
pub(crate) fn simulated(c: &Connection, r: &TaskRun) -> Option<Session> {
    let group = db::get_group(c, &r.group_id).unwrap();
    let member = db::get_member(c, &r.agent_member_id).unwrap();
    Session::open(c, r, &group, &member, "simulated-cli").unwrap()
}
