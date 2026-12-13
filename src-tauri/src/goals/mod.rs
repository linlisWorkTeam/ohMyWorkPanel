//! 用户创建项目目标。推进、暂停和人工验收使用独立状态。

pub(crate) mod changes;
pub use changes::ChangeInput;
pub mod autopilot;
pub mod autopilot_loop;
pub mod dispatch;
pub mod driver;
pub mod runtime;
pub mod scheduler_adapter;
pub mod service;
pub mod store;
pub(crate) mod work;

use serde::{Deserialize, Serialize};

pub type Timestamp = i64;

/// 兼容旧客户端的暂停提醒，0 表示不限制。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GoalBudget {
    pub max_rounds: u32,
    pub max_wall_time_ms: u64,
    pub max_tokens: u64,
    /// 连续多少轮「没有进展」就停。
    pub max_no_progress_rounds: u32,
    /// 连续多少次失败就停。
    pub max_consecutive_failures: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    Draft,
    Active,
    Paused,
    AwaitingApproval,
    AwaitingAcceptance,
    Completed,
    Aborted,
}

impl GoalStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Aborted)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoundVerdict {
    Progress,
    NoProgress,
    Failed,
    /// Agent 认为已达成，需附证据并等待用户终验。
    GoalMet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    GoalMet,
    RoundsExhausted,
    WallTimeExhausted,
    TokensExhausted,
    NoProgress,
    ConsecutiveFailures,
    AbortedByHuman,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalRound {
    pub index: u32,
    pub verdict: RoundVerdict,
    pub tokens_used: u64,
    pub finished_at: Timestamp,
    /// 本轮观察摘要（证据账本）；旧数据为空串。
    #[serde(default)]
    pub summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
}

/// 记录一轮之后引擎给出的下一步。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoundOutcome {
    Continue,
    AwaitApproval,
    AwaitAcceptance,
    Paused,
    Stopped(StopReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalError {
    NotActive,
    NotAwaitingApproval,
    Terminal,
}

impl std::fmt::Display for GoalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotActive => write!(f, "目标未处于运行中"),
            Self::NotAwaitingApproval => write!(f, "目标不在等待审批状态"),
            Self::Terminal => write!(f, "目标已结束，不能再变更"),
        }
    }
}

impl std::error::Error for GoalError {}

impl From<GoalError> for String {
    fn from(error: GoalError) -> Self {
        error.to_string()
    }
}

/// 创建目标的传输层 DTO（Tauri 与 Web 共用）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateGoalInput {
    pub group_id: String,
    #[serde(default)]
    pub version_id: Option<String>,
    pub objective: String,
    #[serde(default)]
    pub budget: Option<GoalBudget>,
    #[serde(default)]
    pub require_approval_each_round: bool,
    /// 创建后是否立即开启自动推进。
    #[serde(default)]
    pub auto_advance: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Acceptance {
    pub decision_id: String,
    pub round_index: u32,
    pub evidence: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AcceptanceInput {
    pub goal_id: String,
    pub decision_id: String,
    pub decision: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: String,
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub acceptance: Option<Acceptance>,
    #[serde(default)]
    pub pause_reason: Option<String>,
    #[serde(default)]
    pub in_flight_run_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "work::public"
    )]
    pub work: Option<work::GoalWork>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<changes::Brief>,
    #[serde(skip)]
    work_tokens: u64,
    #[serde(skip)]
    work_owner: Option<(String, String)>,
    #[serde(skip)]
    pub(crate) generation: String,
    #[serde(skip)]
    pub(crate) web_user: Option<String>,
    #[serde(skip)]
    reminder: Reminder,
    pub group_id: String,
    pub objective: String,
    pub budget: GoalBudget,
    pub status: GoalStatus,
    pub created_at: Timestamp,
    pub started_at: Option<Timestamp>,
    pub rounds: Vec<GoalRound>,
    pub stop_reason: Option<StopReason>,
    /// 每轮结束后是否需要人类确认才能继续。
    pub require_approval_each_round: bool,
    /// 是否允许后台自动推进（默认关闭，必须显式打开）。
    #[serde(default)]
    pub auto_advance: bool,
}

impl Goal {
    pub fn new(
        id: impl Into<String>,
        group_id: impl Into<String>,
        objective: impl Into<String>,
        budget: GoalBudget,
        now: Timestamp,
    ) -> Self {
        Self {
            id: id.into(),
            generation: String::new(),
            web_user: None,
            version_id: None,
            acceptance: None,
            pause_reason: None,
            in_flight_run_id: None,
            work: None,
            brief: None,
            work_tokens: 0,
            work_owner: None,
            reminder: Reminder::default(),
            group_id: group_id.into(),
            objective: objective.into(),
            budget,
            status: GoalStatus::Draft,
            created_at: now,
            started_at: None,
            rounds: Vec::new(),
            stop_reason: None,
            require_approval_each_round: false,
            auto_advance: false,
        }
    }

    pub fn with_auto_advance(mut self) -> Self {
        self.auto_advance = true;
        self
    }

    pub fn with_round_approval(mut self) -> Self {
        self.require_approval_each_round = true;
        self
    }

    pub fn total_tokens(&self) -> u64 {
        self.rounds
            .iter()
            .fold(0_u64, |n, r| n.saturating_add(r.tokens_used))
    }

    /// 启动或从暂停恢复。
    pub fn start(&mut self, now: Timestamp) -> Result<(), GoalError> {
        match self.status {
            GoalStatus::Draft => {
                self.status = GoalStatus::Active;
                self.started_at = Some(now);
                Ok(())
            }
            GoalStatus::Paused => {
                if self.stop_reason.take().is_some() {
                    self.reminder = Reminder {
                        rounds: self.rounds.len() as u32,
                        tokens: self.total_tokens(),
                        from: Some(now),
                    };
                }
                self.acceptance = None;
                self.pause_reason = None;
                self.status = GoalStatus::Active;
                Ok(())
            }
            GoalStatus::Completed | GoalStatus::Aborted => Err(GoalError::Terminal),
            _ => Err(GoalError::NotActive),
        }
    }

    pub fn pause(&mut self) -> Result<(), GoalError> {
        if self.status != GoalStatus::Active {
            return Err(GoalError::NotActive);
        }
        self.status = GoalStatus::Paused;
        self.pause_reason = Some("用户已暂停目标。".into());
        Ok(())
    }

    /// 人类确认后继续下一轮。
    pub fn approve(&mut self) -> Result<(), GoalError> {
        if self.status != GoalStatus::AwaitingApproval {
            return Err(GoalError::NotAwaitingApproval);
        }
        self.status = GoalStatus::Active;
        Ok(())
    }

    pub fn abort_by_human(&mut self) -> Result<(), GoalError> {
        if self.status.is_terminal() {
            return Err(GoalError::Terminal);
        }
        self.status = GoalStatus::Aborted;
        self.pause_reason = None;
        self.stop_reason = Some(StopReason::AbortedByHuman);
        Ok(())
    }

    /// 记录一轮并判断下一步。只有 `Active` 状态可以记录。
    pub fn record_round(
        &mut self,
        verdict: RoundVerdict,
        tokens_used: u64,
        now: Timestamp,
    ) -> Result<RoundOutcome, GoalError> {
        self.record_observed(verdict, tokens_used, now, String::new(), vec![])
    }

    pub(crate) fn record_observed(
        &mut self,
        verdict: RoundVerdict,
        tokens_used: u64,
        now: Timestamp,
        summary: String,
        evidence: Vec<String>,
    ) -> Result<RoundOutcome, GoalError> {
        if self.status.is_terminal() {
            return Err(GoalError::Terminal);
        }
        if self.status != GoalStatus::Active {
            return Err(GoalError::NotActive);
        }

        let index = self.rounds.len() as u32;
        self.rounds.push(GoalRound {
            index,
            verdict,
            tokens_used,
            finished_at: now,
            evidence: if verdict == RoundVerdict::GoalMet && valid_evidence(&evidence) {
                evidence.clone()
            } else {
                vec![]
            },
            summary,
        });

        if verdict == RoundVerdict::GoalMet && valid_evidence(&evidence) {
            self.status = GoalStatus::AwaitingAcceptance;
            self.acceptance = Some(Acceptance {
                decision_id: crate::db::id(),
                round_index: index,
                evidence,
            });
            return Ok(RoundOutcome::AwaitAcceptance);
        }
        if let Some(reason) = self.exhausted(now) {
            self.pause()?;
            self.stop_reason = Some(reason);
            let limit = match reason {
                StopReason::RoundsExhausted => "轮数",
                StopReason::TokensExhausted => "Token",
                StopReason::WallTimeExhausted => "时长",
                StopReason::NoProgress => "无进展轮数",
                StopReason::ConsecutiveFailures => "连续失败次数",
                _ => "预算",
            };
            self.pause_reason = Some(format!("已达旧版{limit}提醒值。确认继续后将重新计数。"));
            return Ok(RoundOutcome::Paused);
        }
        if verdict != RoundVerdict::Progress {
            self.pause()?;
            self.pause_reason = Some(
                match verdict {
                    RoundVerdict::GoalMet => "管理员未提供有效的达成证据，请核实后继续。",
                    RoundVerdict::Failed => "本轮执行失败，请核实后继续。",
                    _ => "尚不能确认本轮进展，请核实后继续。",
                }
                .into(),
            );
            return Ok(RoundOutcome::Paused);
        }
        if self.require_approval_each_round {
            self.status = GoalStatus::AwaitingApproval;
            return Ok(RoundOutcome::AwaitApproval);
        }
        Ok(RoundOutcome::Continue)
    }

    /// 不修改状态，供 UI 或调度器提前展示「下一轮会被哪条护栏挡住」。
    pub fn exhausted(&self, now: Timestamp) -> Option<StopReason> {
        let budget = &self.budget;
        if budget.max_rounds > 0
            && (self.rounds.len() as u32).saturating_sub(self.reminder.rounds) >= budget.max_rounds
        {
            return Some(StopReason::RoundsExhausted);
        }
        if budget.max_wall_time_ms > 0 {
            if let Some(started_at) = self.reminder.from.or(self.started_at) {
                let elapsed = now.saturating_sub(started_at).max(0) as u64;
                if elapsed >= budget.max_wall_time_ms {
                    return Some(StopReason::WallTimeExhausted);
                }
            }
        }
        if budget.max_tokens > 0
            && self.total_tokens().saturating_sub(self.reminder.tokens) >= budget.max_tokens
        {
            return Some(StopReason::TokensExhausted);
        }
        if budget.max_no_progress_rounds > 0
            && self.trailing_no_progress() >= budget.max_no_progress_rounds
        {
            return Some(StopReason::NoProgress);
        }
        if budget.max_consecutive_failures > 0
            && self.trailing_failures() >= budget.max_consecutive_failures
        {
            return Some(StopReason::ConsecutiveFailures);
        }
        None
    }

    fn trailing_no_progress(&self) -> u32 {
        self.rounds
            .iter()
            .rev()
            .take(
                self.rounds
                    .len()
                    .saturating_sub(self.reminder.rounds as usize),
            )
            .take_while(|round| round.verdict == RoundVerdict::NoProgress)
            .count() as u32
    }

    fn trailing_failures(&self) -> u32 {
        self.rounds
            .iter()
            .rev()
            .take(
                self.rounds
                    .len()
                    .saturating_sub(self.reminder.rounds as usize),
            )
            .take_while(|round| round.verdict == RoundVerdict::Failed)
            .count() as u32
    }
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Reminder {
    rounds: u32,
    tokens: u64,
    from: Option<i64>,
}

fn valid_evidence(evidence: &[String]) -> bool {
    (1..=8).contains(&evidence.len())
        && evidence
            .iter()
            .all(|e| !e.trim().is_empty() && !e.contains(['\n', '\r']))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goal(budget: GoalBudget) -> Goal {
        Goal::new("g1", "grp", "把路修好", budget, 1_000)
    }

    fn active(budget: GoalBudget) -> Goal {
        let mut goal = goal(budget);
        goal.start(1_000).unwrap();
        goal
    }

    #[test]
    fn starts_as_draft_and_becomes_active() {
        let mut goal = goal(GoalBudget::default());
        assert_eq!(goal.status, GoalStatus::Draft);
        goal.start(1_000).unwrap();
        assert_eq!(goal.status, GoalStatus::Active);
        assert_eq!(goal.started_at, Some(1_000));
    }

    #[test]
    fn only_valid_evidence_can_open_acceptance() {
        for evidence in [
            vec![],
            vec!["   ".into()],
            vec!["one\ntwo".into()],
            vec!["x".into(); 9],
        ] {
            let mut goal = active(GoalBudget::default());
            let outcome = goal
                .record_observed(RoundVerdict::GoalMet, 1, 2000, String::new(), evidence)
                .unwrap();
            assert_eq!(outcome, RoundOutcome::Paused);
            assert!(goal.acceptance.is_none() && goal.pause_reason.is_some());
        }
        let mut g = active(GoalBudget::default()).with_round_approval();
        let outcome = g
            .record_observed(
                RoundVerdict::GoalMet,
                1,
                2000,
                "done".into(),
                vec!["x".into(); 8],
            )
            .unwrap();
        assert_eq!(outcome, RoundOutcome::AwaitAcceptance);
        assert_eq!(g.status, GoalStatus::AwaitingAcceptance);
        assert!(g.approve().is_err());
    }
    #[test]
    fn all_legacy_caps_only_pause_and_human_confirmation_resets_the_interval() {
        for (limit, v, reason) in [
            (
                "maxRounds",
                RoundVerdict::Progress,
                StopReason::RoundsExhausted,
            ),
            (
                "maxTokens",
                RoundVerdict::Progress,
                StopReason::TokensExhausted,
            ),
            (
                "maxWallTimeMs",
                RoundVerdict::Progress,
                StopReason::WallTimeExhausted,
            ),
            (
                "maxNoProgressRounds",
                RoundVerdict::NoProgress,
                StopReason::NoProgress,
            ),
            (
                "maxConsecutiveFailures",
                RoundVerdict::Failed,
                StopReason::ConsecutiveFailures,
            ),
        ] {
            let b = serde_json::from_value(serde_json::json!({(limit):2})).unwrap();
            let mut g = active(b);
            let initial = g.record_round(v, 1, 1001).unwrap();
            if v != RoundVerdict::Progress {
                assert_eq!(initial, RoundOutcome::Paused);
                g.start(1001).unwrap()
            }
            assert_eq!(g.record_round(v, 1, 1002).unwrap(), RoundOutcome::Paused);
            assert_eq!(g.status, GoalStatus::Paused);
            assert_eq!(g.stop_reason, Some(reason));
            g.start(2000).unwrap();
            assert_eq!(
                g.record_round(RoundVerdict::Progress, 1, 2001).unwrap(),
                RoundOutcome::Continue
            );
            assert_eq!(g.stop_reason, None);
            assert_eq!(g.total_tokens(), 3);
        }
    }

    #[test]
    fn progress_resets_the_no_progress_streak() {
        let mut goal = active(GoalBudget {
            max_no_progress_rounds: 2,
            ..Default::default()
        });
        for i in 1..=3 {
            let verdict = if i == 2 {
                RoundVerdict::Progress
            } else {
                RoundVerdict::NoProgress
            };
            if goal.record_round(verdict, 1, 1000 + i).unwrap() == RoundOutcome::Paused {
                goal.start(1000 + i).unwrap()
            }
            assert_eq!(goal.stop_reason, None)
        }
    }
    #[test]
    fn approval_gate_blocks_until_human_approves() {
        let mut goal = active(GoalBudget::default()).with_round_approval();
        assert_eq!(
            goal.record_round(RoundVerdict::Progress, 1, 2_000).unwrap(),
            RoundOutcome::AwaitApproval
        );
        assert_eq!(goal.status, GoalStatus::AwaitingApproval);
        goal.approve().unwrap();
        assert_eq!(goal.status, GoalStatus::Active);
    }

    #[test]
    fn paused_goal_cannot_record_rounds() {
        let mut goal = active(GoalBudget::default());
        goal.pause().unwrap();
        assert_eq!(
            goal.record_round(RoundVerdict::Progress, 1, 2_000),
            Err(GoalError::NotActive)
        );
    }

    #[test]
    fn terminal_goal_rejects_further_changes() {
        let mut goal = active(GoalBudget::default());
        goal.abort_by_human().unwrap();
        assert_eq!(
            goal.record_round(RoundVerdict::Progress, 1, 3_000),
            Err(GoalError::Terminal)
        );
        assert_eq!(goal.abort_by_human(), Err(GoalError::Terminal));
    }

    #[test]
    fn goal_round_trips_through_json() {
        let mut goal = active(GoalBudget::default());
        goal.record_round(RoundVerdict::Progress, 42, 2_000)
            .unwrap();
        let raw = serde_json::to_string(&goal).unwrap();
        let parsed: Goal = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed, goal);
    }
}
