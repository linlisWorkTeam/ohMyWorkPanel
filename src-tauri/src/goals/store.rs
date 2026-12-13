//! Goal 的 SQLite 持久化。
//!
//! 表结构见 `db_migrations::migrate_v8`。预算以 JSON 快照保存，枚举以 snake_case
//! 字符串落库，便于直接用 sqlite3 排查。

use std::path::Path;

use crate::db;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::{open_db, AppResult};

use super::{Goal, GoalBudget, GoalRound, GoalStatus, RoundVerdict, StopReason};

fn status_to_str(status: GoalStatus) -> &'static str {
    match status {
        GoalStatus::Draft => "draft",
        GoalStatus::Active => "active",
        GoalStatus::Paused => "paused",
        GoalStatus::AwaitingApproval => "awaiting_approval",
        GoalStatus::AwaitingAcceptance => "awaiting_acceptance",
        GoalStatus::Completed => "completed",
        GoalStatus::Aborted => "aborted",
    }
}

fn status_from_str(value: &str) -> AppResult<GoalStatus> {
    Ok(match value {
        "draft" => GoalStatus::Draft,
        "active" => GoalStatus::Active,
        "paused" => GoalStatus::Paused,
        "awaiting_approval" => GoalStatus::AwaitingApproval,
        "awaiting_acceptance" => GoalStatus::AwaitingAcceptance,
        "completed" => GoalStatus::Completed,
        "aborted" => GoalStatus::Aborted,
        other => return Err(format!("未知 goal 状态：{other}")),
    })
}

fn verdict_to_str(verdict: RoundVerdict) -> &'static str {
    match verdict {
        RoundVerdict::Progress => "progress",
        RoundVerdict::NoProgress => "no_progress",
        RoundVerdict::Failed => "failed",
        RoundVerdict::GoalMet => "goal_met",
    }
}

fn verdict_from_str(value: &str) -> AppResult<RoundVerdict> {
    Ok(match value {
        "progress" => RoundVerdict::Progress,
        "no_progress" => RoundVerdict::NoProgress,
        "failed" => RoundVerdict::Failed,
        "goal_met" => RoundVerdict::GoalMet,
        other => return Err(format!("未知轮次判定：{other}")),
    })
}

fn stop_reason_to_str(reason: StopReason) -> &'static str {
    match reason {
        StopReason::GoalMet => "goal_met",
        StopReason::RoundsExhausted => "rounds_exhausted",
        StopReason::WallTimeExhausted => "wall_time_exhausted",
        StopReason::TokensExhausted => "tokens_exhausted",
        StopReason::NoProgress => "no_progress",
        StopReason::ConsecutiveFailures => "consecutive_failures",
        StopReason::AbortedByHuman => "aborted_by_human",
    }
}

fn stop_reason_from_str(value: &str) -> AppResult<StopReason> {
    Ok(match value {
        "goal_met" => StopReason::GoalMet,
        "rounds_exhausted" => StopReason::RoundsExhausted,
        "wall_time_exhausted" => StopReason::WallTimeExhausted,
        "tokens_exhausted" => StopReason::TokensExhausted,
        "no_progress" => StopReason::NoProgress,
        "consecutive_failures" => StopReason::ConsecutiveFailures,
        "aborted_by_human" => StopReason::AbortedByHuman,
        other => return Err(format!("未知停止原因：{other}")),
    })
}

/// 新建目标（不写轮次）。
#[cfg(test)]
pub fn create_goal(db_path: &Path, goal: &Goal) -> AppResult<()> {
    write(db_path, |c| create_conn(c, goal))
}

pub(crate) fn create_conn(conn: &Connection, goal: &Goal) -> AppResult<()> {
    let budget = serde_json::to_string(&goal.budget).map_err(|error| error.to_string())?;
    conn.execute(
        r#"INSERT INTO goals
           (id, group_id, objective, status, budget_json, require_approval_each_round,
            created_at, started_at, stop_reason, auto_advance)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"#,
        params![
            goal.id,
            goal.group_id,
            goal.objective,
            status_to_str(goal.status),
            budget,
            goal.require_approval_each_round as i64,
            goal.created_at,
            goal.started_at,
            goal.stop_reason.map(stop_reason_to_str),
            goal.auto_advance as i64,
        ],
    )
    .map_err(|error| error.to_string())?;
    save_state(conn, goal)
}

/// 更新目标的可变字段（状态、启动时间、停止原因、审批开关、预算）。
#[cfg(test)]
fn save_goal(db_path: &Path, goal: &Goal) -> AppResult<()> {
    write(db_path, |c| save_goal_conn(c, goal))
}

pub(crate) fn save_goal_conn(conn: &rusqlite::Connection, goal: &Goal) -> AppResult<()> {
    let budget = serde_json::to_string(&goal.budget).map_err(|error| error.to_string())?;
    let changed = conn
        .execute(
            r#"UPDATE goals SET
                 objective = ?2, status = ?3, budget_json = ?4,
                 require_approval_each_round = ?5, started_at = ?6, stop_reason = ?7,
                 auto_advance = ?8
               WHERE id = ?1 AND group_id=?9"#,
            params![
                goal.id,
                goal.objective,
                status_to_str(goal.status),
                budget,
                goal.require_approval_each_round as i64,
                goal.started_at,
                goal.stop_reason.map(stop_reason_to_str),
                goal.auto_advance as i64,
                goal.group_id,
            ],
        )
        .map_err(|error| error.to_string())?;
    if changed == 0 {
        return Err(format!("goal 不存在：{}", goal.id));
    }
    save_state(conn, goal)
}

/// Acquire the writer before checking permissions or the group slot.
pub(super) fn write<T>(path: &Path, f: impl FnOnce(&Connection) -> AppResult<T>) -> AppResult<T> {
    let mut c = open_db(path)?;
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let result = f(&tx)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(result)
}

/// Compatibility path for the injected synchronous driver only.
pub fn persist_goal(path: &Path, g: &Goal) -> AppResult<()> {
    write(path, |c| {
        let mut current = super::service::snapshot(c, &g.id)?;
        if current.generation != g.generation
            || current.status != GoalStatus::Active
            || g.rounds.len() != current.rounds.len() + 1
            || !g.rounds.starts_with(&current.rounds)
            || current.version_id != g.version_id
            || current.group_id != g.group_id
            || current.in_flight_run_id.is_some()
        {
            return Err("目标轮次已变化，请刷新。".into());
        }
        super::service::require_project(c, &current)?;
        current.rounds = g.rounds.clone();
        current.status = g.status;
        current.acceptance = g.acceptance.clone();
        current.stop_reason = g.stop_reason;
        current.pause_reason = g.pause_reason.clone();
        save_round(c, &current)
    })
}

pub(super) fn save_round(c: &Connection, g: &Goal) -> AppResult<()> {
    let round = g.rounds.last().ok_or("缺失轮次。")?;
    append_round_conn(c, &g.id, round)?;
    save_goal_conn(c, g)
}

#[cfg(test)]
pub fn append_round(db_path: &Path, goal_id: &str, round: &GoalRound) -> AppResult<()> {
    let conn = open_db(db_path)?;
    append_round_conn(&conn, goal_id, round)
}

fn append_round_conn(
    conn: &rusqlite::Connection,
    goal_id: &str,
    round: &GoalRound,
) -> AppResult<()> {
    conn.execute(
        r#"INSERT INTO goal_rounds (goal_id, idx, verdict, tokens_used, finished_at, summary)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6)"#,
        params![
            goal_id,
            round.index as i64,
            verdict_to_str(round.verdict),
            i64::try_from(round.tokens_used).unwrap_or(i64::MAX),
            round.finished_at,
            round.summary,
        ],
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}

/// 读取单个目标（含全部轮次）；不存在返回 `None`。
pub fn load_goal(db_path: &Path, goal_id: &str) -> AppResult<Option<Goal>> {
    let mut conn = open_db(db_path)?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let result = load_goal_conn(&tx, goal_id)?;
    if let Some(goal) = &result {
        crate::groups::guide_access::require_visible(&tx, &goal.group_id)?;
    }
    Ok(result)
}

pub(crate) fn load_goal_conn(
    conn: &rusqlite::Connection,
    goal_id: &str,
) -> AppResult<Option<Goal>> {
    let row = conn
        .query_row(
            r#"SELECT id, group_id, objective, status, budget_json,
                      require_approval_each_round, created_at, started_at, stop_reason,
                      COALESCE(auto_advance, 0)
               FROM goals WHERE id = ?1"#,
            [goal_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, Option<i64>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, i64>(9)?,
                ))
            },
        )
        .optional()
        .map_err(|error| error.to_string())?;

    let Some((
        id,
        group_id,
        objective,
        status,
        budget,
        approval,
        created_at,
        started_at,
        stop,
        auto_advance,
    )) = row
    else {
        return Ok(None);
    };

    let budget: GoalBudget = serde_json::from_str(&budget).map_err(|error| error.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT idx, verdict, tokens_used, finished_at, COALESCE(summary,'') FROM goal_rounds WHERE goal_id = ?1 ORDER BY idx ASC",
        )
        .map_err(|error| error.to_string())?;
    let raw_rounds = stmt
        .query_map([goal_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;

    let mut state = State::load(conn, &id, &group_id)?;
    let mut rounds = Vec::with_capacity(raw_rounds.len());
    for (index, verdict, tokens_used, finished_at, summary) in raw_rounds {
        rounds.push(GoalRound {
            index: index as u32,
            verdict: verdict_from_str(&verdict)?,
            tokens_used: tokens_used.max(0) as u64,
            evidence: state.evidence.remove(&(index as u32)).unwrap_or_default(),
            finished_at,
            summary,
        });
    }

    Ok(Some(Goal {
        brief: state.brief,
        work: state.work,
        work_tokens: state.work_tokens,
        work_owner: state.work_owner,
        generation: state.generation,
        web_user: state.web_user,
        version_id: state.version_id,
        acceptance: state.acceptance,
        pause_reason: state.pause_reason,
        in_flight_run_id: if status == "active" {
            super::scheduler_adapter::in_flight(conn, goal_id)?
        } else {
            None
        },
        reminder: state.reminder,
        id,
        group_id,
        objective,
        budget,
        status: status_from_str(&status)?,
        created_at,
        started_at,
        rounds,
        stop_reason: stop.as_deref().map(stop_reason_from_str).transpose()?,
        require_approval_each_round: approval != 0,
        auto_advance: auto_advance != 0,
    }))
}

/// Metadata shares the same transaction as the legacy goal and round rows.
/// Bind the value to both IDs so a copied setting cannot authorize another goal.
#[derive(Default, Serialize, Deserialize)]
struct State {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended_at: Option<i64>,
    #[serde(default)]
    brief: Option<super::changes::Brief>,
    #[serde(default)]
    work: Option<super::work::GoalWork>,
    #[serde(default)]
    work_tokens: u64,
    #[serde(default)]
    work_owner: Option<(String, String)>,
    id: String,
    group: String,
    version_id: Option<String>,
    generation: String,
    web_user: Option<String>,
    acceptance: Option<super::Acceptance>,
    pause_reason: Option<String>,
    reminder: super::Reminder,
    evidence: std::collections::BTreeMap<u32, Vec<String>>,
}

impl State {
    fn load(c: &Connection, id: &str, group: &str) -> AppResult<Self> {
        let Some(raw) = db::get_setting_str(c, &format!("goal.state.{id}"))? else {
            return Ok(Self::default());
        };
        let s: Self = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        if s.id != id || s.group != group {
            return Err("目标与所属群不匹配。".into());
        }
        Ok(s)
    }
}

fn save_state(c: &Connection, g: &Goal) -> AppResult<()> {
    // Keep the terminal transition time stable across subsequent saves.
    let ended_at = if matches!(g.status, GoalStatus::Completed | GoalStatus::Aborted) {
        Some(
            State::load(c, &g.id, &g.group_id)?
                .ended_at
                .unwrap_or_else(db::now),
        )
    } else {
        None
    };
    let state = State {
        ended_at,
        brief: g.brief.clone(),
        work: g.work.clone(),
        work_tokens: g.work_tokens,
        work_owner: g.work_owner.clone(),
        id: g.id.clone(),
        group: g.group_id.clone(),
        version_id: g.version_id.clone(),
        generation: g.generation.clone(),
        web_user: g.web_user.clone(),
        acceptance: g.acceptance.clone(),
        pause_reason: g.pause_reason.clone(),
        reminder: g.reminder.clone(),
        evidence: g
            .rounds
            .iter()
            .filter(|r| !r.evidence.is_empty())
            .map(|r| (r.index, r.evidence.clone()))
            .collect(),
    };
    db::set_setting_str(
        c,
        &format!("goal.state.{}", g.id),
        &serde_json::to_string(&state).map_err(|e| e.to_string())?,
    )
}

/// Keep an entire group projection on one read snapshot. A switch from
/// one active goal to another must never show both holding the group slot.
pub(super) fn select_goals(
    path: &Path,
    group: Option<&str>,
    user: Option<&str>,
) -> AppResult<Vec<Goal>> {
    let mut c = open_db(path)?;
    let tx = c.transaction().map_err(|e| e.to_string())?;
    let mut goals = Vec::new();
    let (sql, bind) = if let Some(group) = group {
        crate::groups::guide_access::require_visible(&tx, group)?;
        if let Some(user) = user {
            db::require_group_access(&tx, user, group)?;
        }
        (
            "SELECT id FROM goals WHERE group_id=?1 ORDER BY created_at DESC,rowid DESC",
            group,
        )
    } else {
        (
            "SELECT id FROM goals WHERE status=?1 AND group_id NOT IN (SELECT id FROM groups WHERE archived<>0) ORDER BY created_at,rowid",
            "active",
        )
    };
    let mut stmt = tx.prepare(sql).map_err(|e| e.to_string())?;
    let ids = stmt
        .query_map([bind], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    for id in ids {
        if let Some(mut goal) = load_goal_conn(&tx, &id.map_err(|e| e.to_string())?)? {
            if group.is_some() {
                super::changes::project(&tx, &mut goal, user)?;
            }
            goals.push(goal)
        }
    }
    Ok(goals)
}

pub fn list_goals(path: &Path, group: &str) -> AppResult<Vec<Goal>> {
    select_goals(path, Some(group), None)
}

pub fn list_active_goals(path: &Path) -> AppResult<Vec<Goal>> {
    select_goals(path, None, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{id, init_db, now};
    use tempfile::NamedTempFile;

    fn db() -> NamedTempFile {
        let file = NamedTempFile::new().unwrap();
        init_db(file.path()).unwrap();
        file
    }

    fn sample_goal(group: &str) -> Goal {
        Goal::new(id(), group, "把首页渲染出来", GoalBudget::default(), now())
    }

    #[test]
    fn round_trips_goal_with_rounds() {
        let file = db();
        let mut goal = sample_goal("grp-1");
        goal.start(now()).unwrap();
        goal.record_round(RoundVerdict::Progress, 12, now())
            .unwrap();
        create_goal(file.path(), &goal).unwrap();
        save_goal(file.path(), &goal).unwrap();
        for round in &goal.rounds {
            append_round(file.path(), &goal.id, round).unwrap();
        }

        let loaded = load_goal(file.path(), &goal.id).unwrap().unwrap();
        assert_eq!(loaded, goal);
    }

    #[test]
    fn save_goal_persists_terminal_state() {
        let file = db();
        let mut goal = sample_goal("grp-1");
        goal.start(now()).unwrap();
        create_goal(file.path(), &goal).unwrap();
        goal.abort_by_human().unwrap();
        save_goal(file.path(), &goal).unwrap();

        let loaded = load_goal(file.path(), &goal.id).unwrap().unwrap();
        assert_eq!(loaded.status, GoalStatus::Aborted);
        assert_eq!(loaded.stop_reason, Some(StopReason::AbortedByHuman));
    }

    #[test]
    fn lists_goals_newest_first() {
        let file = db();
        let mut older = sample_goal("grp-2");
        older.created_at = 1_000;
        let mut newer = sample_goal("grp-2");
        newer.created_at = 2_000;
        create_goal(file.path(), &older).unwrap();
        create_goal(file.path(), &newer).unwrap();

        let goals = list_goals(file.path(), "grp-2").unwrap();

        assert_eq!(goals.len(), 2);
        assert_eq!(goals[0].id, newer.id);
        assert_eq!(goals[1].id, older.id);
    }

    #[test]
    fn missing_goal_returns_none() {
        let file = db();
        assert!(load_goal(file.path(), "nope").unwrap().is_none());
    }

    #[test]
    fn saving_unknown_goal_fails() {
        let file = db();
        let goal = sample_goal("grp-3");
        let error = save_goal(file.path(), &goal).err().unwrap();
        assert!(error.contains("goal 不存在"));
    }
}
