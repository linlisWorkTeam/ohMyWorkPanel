use super::*;
use crate::adapters::{self, codex::Auth, manifest::SpawnSpec, AdapterKind};
use crate::agents::effort::{self, Input};
use crate::scheduler::{get_execution_context, CliTurn, EventSender, SchedulerState};
use std::fs;
use std::sync::{
    atomic::{AtomicBool, AtomicU64},
    Arc,
};

fn state(dir: &TempDir) -> SchedulerState {
    SchedulerState {
        db_path: dir.path().join("test.sqlite3"),
        event_sender: EventSender::Web(tokio::sync::broadcast::channel(4).0),
        cancellations: Default::default(),
        scheduling_groups: Default::default(),
        live_sessions: Default::default(),
    }
}

#[tokio::test]
async fn a_missing_session_rebuilds_with_the_same_effort_and_a_model_error_never_retries() {
    const ID: &str = "658836ca-0706-48d3-ab2a-f304dd23f9c1";
    const NEW: &str = "43624128-4607-4383-894a-469759f6a477";
    let (dir, mut c) = fixture();
    let state = state(&dir);
    let root = dir.path();
    let program = adapters::fixture_cli(root);
    c.execute(
        "UPDATE agent_profiles SET adapter='codex', model='o3' WHERE member_id IN ('a','b')",
        [],
    )
    .unwrap();
    complete(&c, &run(&c, "a", "v1"), ID);
    let tx = c.transaction().unwrap();
    effort::update(
        &tx,
        "g",
        "a",
        Input {
            expected_adapter: "codex".into(),
            effort: Some("high".into()),
        },
    )
    .unwrap();
    tx.commit().unwrap();
    assert!(effort::load(&c, "b", "codex").unwrap().is_none());
    let r = run(&c, "a", "v1");
    let mut session = simulated(&c, &r).unwrap();
    assert_eq!(session.id.as_deref(), Some(ID));
    let ctx = get_execution_context(&state, &r.id).unwrap();
    let level = effort::load(&c, &ctx.agent.id, "codex").unwrap();
    let spec = SpawnSpec::Builtin(AdapterKind::Codex);
    let turn = CliTurn {
        launch: adapters::Invocation {
            spec: &spec,
            executable: &program,
            workspace: root,
            runner: None,
            model: ctx.agent.model.as_deref(),
            effort: level.as_deref(),
            timeout_secs: Some(10),
            auth: &Auth::Native,
        },
        token: &Arc::new(AtomicBool::new(false)),
        delta_count: &AtomicU64::new(0),
        evidence_seen: &AtomicBool::new(false),
    };
    fs::write(
        root.join("stdout"),
        format!(r#"{{"type":"thread.started","thread_id":"{NEW}"}}"#),
    )
    .unwrap();
    fs::write(root.join("stderr"), "").unwrap();
    let no_output = |_, _, _| std::future::ready(Ok(()));
    fs::write(
        root.join("resume-error"),
        "Model rejected this reasoning level",
    )
    .unwrap();
    let error = turn
        .run(&state.db_path, &ctx, Some(&mut session), no_output, |_| {
            Ok(())
        })
        .await
        .unwrap_err();
    assert!(error.contains("Model rejected"));
    assert_eq!(session.id.as_deref(), Some(ID));
    assert_eq!(
        fs::read(root.join("argv")).unwrap(),
        fs::read(root.join("resume-argv")).unwrap()
    );

    fs::write(
        root.join("resume-error"),
        format!("Session not found: {ID}"),
    )
    .unwrap();
    let captured = turn
        .run(&state.db_path, &ctx, Some(&mut session), no_output, |_| {
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(captured.as_deref(), Some(NEW));
    let old = fs::read_to_string(root.join("resume-argv")).unwrap();
    let fresh = fs::read_to_string(root.join("argv")).unwrap();
    let flags = "-m\no3\n-c\nmodel_reasoning_effort=\"high\"\n";
    assert!(old.starts_with(&format!(
        "exec\nresume\n--json\n--skip-git-repo-check\n{flags}{ID}\n"
    )));
    assert_eq!(
        fresh,
        format!("exec\n--json\n--skip-git-repo-check\n{flags}{}", ctx.prompt)
    );
    assert!(!ctx.prompt.contains("model_reasoning_effort"));
    session.save(&c, &r, captured.as_deref()).unwrap();
    assert_eq!(status(&c, &r).as_deref(), Some("rebuilt"));
}

#[tokio::test]
async fn corrupt_effort_is_rejected_before_the_scheduler_attempts_execution() {
    let (dir, c) = fixture();
    c.execute(
        "UPDATE agent_profiles SET adapter='mock' WHERE member_id='a'",
        [],
    )
    .unwrap();
    let state = state(&dir);
    let r = run(&c, "a", "v1");
    let ctx = get_execution_context(&state, &r.id).unwrap();
    db::set_setting_str(&c, "worker.effort.a", "bad-json").unwrap();
    let error = crate::scheduler::run_agent(&state, &ctx, &Arc::new(AtomicBool::new(false)))
        .await
        .unwrap_err();
    assert!(error.contains("推理强度"));
}
