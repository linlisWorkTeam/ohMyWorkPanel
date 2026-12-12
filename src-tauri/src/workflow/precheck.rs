//! Administrator precheck execution, isolated from normal group chat.
use super::{acceptance, access, report};
use crate::{
    db::{self, AppResult},
    models::{Group, TaskRun},
};
use rusqlite::{Connection, OptionalExtension};

const INVALID: &str = "预验收结论无效，请管理员重新预验收。";
const STALE: &str = "预验收报告或管理员已变更，请重新预验收。";

pub(crate) fn start(
    c: &Connection,
    g: &Group,
    sender: &str,
    version: &str,
    report_id: &str,
) -> AppResult<String> {
    let id = access::enqueue_precheck(c, g, sender, version)?;
    let marker = serde_json::json!({"versionId":version,"reportId":report_id});
    db::insert_run_event(c, &id, "version_precheck", &marker.to_string())?;
    Ok(id)
}

pub(crate) fn marked(c: &Connection, id: &str) -> AppResult<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind='version_precheck')",
        [id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn abandon(c: &Connection, id: &str, reason: &str) -> AppResult<()> {
    if marked(c, id)? {
        acceptance::finish(c, id, false, reason, vec![], vec![])?;
    }
    Ok(())
}

pub(crate) fn stale(c: &Connection, id: &str) -> AppResult<bool> {
    Ok(marked(c, id)? && acceptance::active(c, id)?.is_none())
}

pub(crate) fn ready(c: &Connection, id: &str) -> AppResult<bool> {
    if !stale(c, id)? {
        return Ok(true);
    }
    db::cancel_run_in_tx(c, id)?;
    abandon(c, id, STALE)?;
    Ok(false)
}

pub(crate) fn prompt(c: &Connection, run: &TaskRun) -> AppResult<String> {
    let a = acceptance::active(c, &run.id)?.ok_or(STALE)?;
    if a.admin_member_id != run.agent_member_id {
        return Err(STALE.into());
    }
    Ok(format!(
        "只根据本次版本交付报告逐项预验收，列明问题与风险。不要执行其他任务或修改文件。预验收通过后仍需用户终验，不能代替用户决定发布。\n{}\n最后一行单独输出 !precheck {{\"decision\":\"pass\",\"reason\":\"预验收理由\",\"issues\":[],\"risks\":[]}}。未通过时 decision 用 reject，问题与风险逐项填入字符串数组。不要混入其他指令。若要指定独立审查人，可在末行前单独写 !review @成员名。",report::prompt(&a.report)))
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Verdict {
    decision: String,
    reason: String,
    issues: Vec<String>,
    risks: Vec<String>,
}

fn parse(output: &str) -> AppResult<Verdict> {
    let body = super::wave::read_control(output, Some("precheck ")).map_err(|_| INVALID)?;
    let v: Verdict = serde_json::from_str(&body).map_err(|_| INVALID)?;
    let plain = |s: &str| {
        !s.trim().is_empty() && s.chars().count() <= 2000 && !s.chars().any(char::is_control)
    };
    if !matches!(v.decision.as_str(), "pass" | "reject")
        || !plain(&v.reason)
        || !v.issues.iter().chain(&v.risks).all(|s| plain(s))
    {
        return Err(INVALID.into());
    }
    Ok(v)
}

// Bind both the approval and the preview to the actual output row. A
// message quoting a control line from another task carries no authority.
fn stored(c: &Connection, id: &str, status: &str, text: &str) -> AppResult<bool> {
    let content:Option<String>=c.query_row(
        "SELECT m.content FROM task_runs t JOIN messages m ON m.id=t.output_message_id
           AND m.group_id=t.group_id AND m.sender_member_id=t.agent_member_id AND m.parent_run_id=t.id
         WHERE t.id=?1 AND t.status=?2 AND m.status='completed' AND t.parent_run_id IS NULL
           AND ((?2='completed' AND (t.review_status IS NULL OR t.review_status='approved'))
             OR (?2='awaiting_review' AND t.review_status='pending'))",
        [id,status],|r|r.get(0)).optional().map_err(|e|e.to_string())?;
    Ok(content.is_some_and(|s| crate::message_content::extract_channel_text(&s, "final") == text))
}

pub(crate) fn review_preview(c: &Connection, id: &str, text: &str) -> AppResult<Option<String>> {
    if !marked(c, id)? || !stored(c, id, "awaiting_review", text)? {
        return Ok(None);
    }
    if acceptance::active(c, id)?.is_none() {
        return Ok(Some(STALE.into()));
    }
    let Ok(v) = parse(text) else {
        return Ok(Some(INVALID.into()));
    };
    let decision = if v.decision == "pass" {
        "通过"
    } else {
        "未通过"
    };
    let mut lines = vec![format!("待审核的预验收意见（{decision}）\n{}", v.reason)];
    lines.extend(v.issues.iter().map(|issue| format!("问题 · {issue}")));
    lines.extend(v.risks.iter().map(|risk| format!("风险 · {risk}")));
    Ok(Some(lines.join("\n")))
}

pub(crate) fn publish(c: &Connection, run: &TaskRun, text: &str) -> AppResult<bool> {
    if !marked(c, &run.id)? {
        return Ok(false);
    }
    if stored(c, &run.id, "completed", text)? {
        match parse(text) {
            Ok(v) => acceptance::finish(
                c,
                &run.id,
                v.decision == "pass",
                &v.reason,
                v.issues,
                v.risks,
            )?,
            Err(reason) => abandon(c, &run.id, &reason)?,
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    const PASS: &str = r#"!precheck {"decision":"pass","reason":"all tests","issues":[],"risks":["missing docs"]}"#;

    #[test]
    fn precheck_is_a_single_final_command_with_explicit_evidence_and_no_other_action() {
        let answer = format!("result\n!review @Agent B\n{PASS}\r\n");
        let verdict = parse(&answer).unwrap();
        assert_eq!(verdict.decision, "pass");
        assert_eq!(verdict.reason, "all tests");
        assert!(verdict.issues.is_empty());
        assert_eq!(verdict.risks, ["missing docs"]);
        assert!(parse(&PASS.replace("pass", "reject")).is_ok());
        for invalid in [
            format!("> {PASS}"),
            format!("    {PASS}"),
            format!("~~~\n{PASS}\n~~~"),
            format!("{PASS}\ntrailing"),
            format!("{PASS}\n{PASS}"),
            format!("!delegate @B\n{PASS}"),
            format!("!review @B\n!review @C\n{PASS}"),
            format!("!wave-check {{}}\n{PASS}"),
            format!("!delivery {{}}\n{PASS}"),
            PASS.replace("pass", "approved"),
            PASS.replace("all tests", " "),
            PASS.replace("missing docs", "  "),
            PASS.replace("\"issues\":[],", ""),
            PASS.replace("\"issues\":[],", "\"issues\":[],\"extra\":false,"),
        ] {
            assert!(parse(&invalid).is_err(), "{invalid}");
        }
    }
}
