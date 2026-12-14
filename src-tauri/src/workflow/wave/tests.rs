use super::*;
use crate::{db, workflow as wf};
use rusqlite::params;

fn init(names: &[&str]) -> (tempfile::NamedTempFile, Connection, Group, Vec<Wave>) {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let c = db::open_db(file.path()).unwrap();
    c.execute_batch("INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,created_at)
                VALUES('g','project','/tmp/example','u','a',1),('h','other','/tmp/example','x','y',1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id) VALUES
                ('u','g','user','Owner','','',1,'seed-user-root'),
                ('a','g','agent','Admin','','manager',1,NULL),('b','g','agent','Builder','','build',1,NULL),
                ('c','g','agent','Tester','','test',1,NULL),('y','h','agent','Other','','outside',1,NULL);
        INSERT INTO agent_profiles(member_id,adapter,runtime_status,updated_at) VALUES
                ('a','mock','ready',1),('b','mock','ready',1),('c','mock','ready',1);
        INSERT INTO project_versions(id,group_id,name,kind,status,what,created_at,updated_at) VALUES('v','g','v1','draft','planning','offline',1,1);").unwrap();
    let g = db::get_group(&c, "g").unwrap();
    let (_, waves) = wf::approve_waves(
        &c,
        "v",
        &wf::ApproveWavesInput {
            waves: names
                .iter()
                .map(|s| wf::ApproveWaveItem { title: (*s).into() })
                .collect(),
        },
    )
    .unwrap();
    (file, c, g, waves)
}

fn play(c: &Connection, g: &Group) -> String {
    wf::versions::write(c, |c| {
        let wave = wf::play_version_roadmap(c, "v")?.unwrap();
        start(c, g, "u", &wave)
    })
    .unwrap()
}
fn queued(c: &Connection) -> TaskRun {
    let mut runs = db::get_runs(c, "g")
        .unwrap()
        .into_iter()
        .filter(|r| r.status == "queued");
    let r = runs.next().expect("missing Wave task");
    assert!(runs.next().is_none());
    assert!(ready(c, &r.id).unwrap());
    r
}
fn settle(c: &Connection, r: &TaskRun, text: &str) {
    let msg = db::id();
    wf::versions::write(c,|c|{
        c.execute("INSERT INTO messages SELECT ?1,group_id,agent_member_id,id,?2,'completed',2 FROM task_runs WHERE id=?3",params![msg,text,r.id]).unwrap();
        c.execute("UPDATE task_runs SET status='completed',output_message_id=?1 WHERE id=?2",params![msg,r.id]).unwrap();
        let run=db::get_runs(c,"g").unwrap().into_iter().find(|other|other.id==r.id).unwrap();
        assert!(publish(c,&run,text)?);
        assert!(publish(c,&run,text)?);
        Ok(())
    }).unwrap()
}
const PLAN: &str = r#"!wave-plan {"title":"cache","tasks":[{"memberId":"b","instruction":"create cache"},{"memberId":"c","instruction":"test cache"}]}"#;
const NEXT: &str = r#"!wave-check {"decision":"next","reason":"verified"}"#;
const DONE: &str = r#"!wave-check {"decision":"complete","reason":"all verified"}"#;
#[test]
fn legacy_manager_chatbot_cannot_start_or_resume_a_wave() {
    for resume in [false, true] {
        let (_file, c, g, waves) = init(&[]);
        if resume {
            play(&c, &g);
            wf::pause_version_roadmap(&c, "v").unwrap();
        }
        c.execute("UPDATE members SET kind='chatbot' WHERE id='a'", [])
            .unwrap();
        let before = db::get_runs(&c, "g").unwrap().len();
        let result = wf::versions::write(&c, |c| {
            let wave = wf::play_version_roadmap(c, "v")?.unwrap();
            start(c, &g, "u", &wave)
        });
        assert!(result.is_err(), "resume={resume}");
        assert_eq!(wf::get_wave(&c, &waves[0].id).unwrap().play_state, "paused");
        assert_eq!(db::get_runs(&c, "g").unwrap().len(), before);
        assert!(wf::approval::approved(&c, "v").unwrap());
    }
}

#[test]
fn conflicting_versions_block_both_wave_claim_and_publication() {
    for claimed in [false, true] {
        let (_file, c, g, waves) = init(&[]);
        play(&c, &g);
        let plan = queued(&c);
        db::insert_run_event(&c, &plan.id, "version_binding", r#"{"versionId":"v"}"#).unwrap();
        if claimed {
            settle(&c, &plan, PLAN);
        } else {
            assert!(!ready(&c, &plan.id).unwrap());
        }
        assert_eq!(wf::get_wave(&c, &waves[0].id).unwrap().play_state, "paused");
        assert_eq!(db::get_runs(&c, "g").unwrap().len(), 1);
    }
}

#[test]
fn legacy_manager_chatbot_cannot_claim_or_publish_an_already_assigned_plan() {
    for claimed in [false, true] {
        let (_file, c, g, waves) = init(&[]);
        play(&c, &g);
        let plan = queued(&c);
        c.execute("UPDATE members SET kind='chatbot' WHERE id='a'", [])
            .unwrap();
        if claimed {
            settle(&c, &plan, PLAN);
            assert_eq!(run_by_id(&c, &plan.id).unwrap().status, "completed");
        } else {
            assert!(!ready(&c, &plan.id).unwrap());
            assert_eq!(run_by_id(&c, &plan.id).unwrap().status, "cancelled");
        }
        let wave = wf::get_wave(&c, &waves[0].id).unwrap();
        assert_eq!(wave.play_state, "paused");
        assert!(!wave.summary.is_empty());
        assert_eq!(db::get_runs(&c, "g").unwrap().len(), 1);
    }
}

#[test]
fn legacy_manager_change_prevents_check_but_not_a_chatbot_worker_delivery() {
    let (_file, c, g, waves) = init(&[]);
    c.execute("UPDATE members SET kind='chatbot' WHERE id='b'", [])
        .unwrap();
    play(&c, &g);
    settle(&c, &queued(&c), PLAN);
    let worker = queued(&c);
    assert_eq!(worker.agent_member_id, "b");
    settle(&c, &worker, "analysis from bot");
    settle(&c, &queued(&c), "tests passed");
    let check = queued(&c);
    assert!(prompt(&c, &check)
        .unwrap()
        .unwrap()
        .contains("analysis from bot"));
    c.execute("UPDATE members SET kind='chatbot' WHERE id='a'", [])
        .unwrap();
    settle(&c, &check, DONE);
    assert_eq!(wf::get_wave(&c, &waves[0].id).unwrap().status, "paused");
    assert_eq!(run_by_id(&c, &worker.id).unwrap().status, "completed");
    assert_eq!(db::get_runs(&c, "g").unwrap().len(), 4);
}

#[test]
fn approval_is_a_single_reservation_and_not_an_execution_or_release() {
    let (_file, c, g, waves) = init(&[]);
    assert_eq!(waves.len(), 1);
    assert!(db::get_runs(&c, "g").unwrap().is_empty());
    let id = play(&c, &g);
    assert_eq!(queued(&c).id, id);
    assert!(wf::advance_wave_phase(&c, &waves[0].id).is_err());
    assert!(wf::mark_released(&c, "v", None).is_err());
}
#[test]
fn ordered_work_waits_for_review_and_resumes_after_restart_without_replay() {
    let (file, c, g, waves) = init(&["first", "second"]);
    assert!(wf::play_wave(&c, &waves[1].id).is_err());
    play(&c, &g);
    let planner = queued(&c);
    let context = prompt(&c, &planner).unwrap().unwrap();
    assert!(
        context.contains("!wave-plan") && context.contains("build") && !context.contains("outside")
    );
    settle(&c, &planner, PLAN);
    let first = queued(&c);
    assert_eq!(first.agent_member_id, "b");
    wf::pause_version_roadmap(&c, "v").unwrap();
    settle(&c, &first, "secret deliverable");
    assert_eq!(db::get_runs(&c, "g").unwrap().len(), 2);
    drop(c);
    let c = db::open_db(file.path()).unwrap();
    play(&c, &g);
    let second = queued(&c);
    assert_eq!(second.agent_member_id, "c");
    assert!(!prompt(&c, &second)
        .unwrap()
        .unwrap()
        .contains("secret deliverable"));
    settle(&c, &second, "tests passed");
    let check = queued(&c);
    let ctx = prompt(&c, &check).unwrap().unwrap();
    assert!(ctx.contains("secret deliverable") && ctx.contains("tests passed"));
    wf::pause_wave(&c, &waves[0].id).unwrap();
    settle(&c, &check, DONE);
    assert_eq!(db::get_runs(&c, "g").unwrap().len(), 4);
    play(&c, &g);
    assert_eq!(queued(&c).agent_member_id, "a");
    assert_eq!(wf::get_wave(&c, &waves[0].id).unwrap().status, "done");
    assert_eq!(wf::get_wave(&c, &waves[1].id).unwrap().title, "second");
}
#[test]
fn malformed_or_mixed_plan_pauses_without_partial_dispatch() {
    let (_file, c, g, waves) = init(&[]);
    for text in [
        PLAN.replace("\"c\"", "\"y\""),
        format!("!delegate @Tester\n{PLAN}"),
        format!("{PLAN}\nlater"),
        "".into(),
        format!("~~~\n{PLAN}\n~~~"),
    ] {
        play(&c, &g);
        let r = queued(&c);
        settle(&c, &r, &text);
        let wave = wf::get_wave(&c, &waves[0].id).unwrap();
        assert_eq!(wave.status, "paused");
        assert!(!wave.summary.is_empty());
        assert!(db::get_runs(&c, "g")
            .unwrap()
            .iter()
            .all(|r| r.agent_member_id == "a"));
    }
}
#[test]
fn next_and_complete_are_admin_only_and_do_not_grant_release() {
    let (_file, c, g, _) = init(&[]);
    play(&c, &g);
    for check in [NEXT, DONE] {
        for text in [PLAN, "success", "passed", check] {
            let r = queued(&c);
            settle(&c, &r, text);
        }
    }
    let waves = wf::list_waves(&c, "v").unwrap();
    assert_eq!(waves.len(), 2);
    assert!(waves.iter().all(|w| w.status == "done"));
    assert_eq!(
        wf::get_version(&c, "v").unwrap().status,
        "awaiting_acceptance"
    );
    assert!(wf::play_version_roadmap(&c, "v").is_err());
    assert!(wf::mark_released(&c, "v", None).is_err());
}

const EXTRA: &str =
    r#"!wave-plan {"title":"fix","tasks":[{"memberId":"b","instruction":"fix invalidation"}]}"#;

#[test]
fn rejection_keeps_completed_evidence_and_only_replans_missing_tasks() {
    let (_f, c, g, waves) = init(&[]);
    play(&c, &g);
    for text in [
        PLAN,
        "build result",
        "test result",
        r#"!wave-check {"decision":"reject","reason":"missing invalidation"}"#,
    ] {
        let r = queued(&c);
        settle(&c, &r, text)
    }
    assert_eq!(get_wave(&c, &waves[0].id).unwrap().status, "paused");
    play(&c, &g);
    let planner = queued(&c);
    let ctx = prompt(&c, &planner).unwrap().unwrap();
    assert!(ctx.contains("missing invalidation") && !ctx.contains("build result"));
    settle(&c, &planner, PLAN);
    assert_eq!(get_wave(&c, &waves[0].id).unwrap().status, "paused");
    play(&c, &g);
    for text in [EXTRA, "fixed"] {
        let r = queued(&c);
        settle(&c, &r, text)
    }
    let check = queued(&c);
    let ctx = prompt(&c, &check).unwrap().unwrap();
    assert!(ctx.contains("build result") && ctx.contains("test result") && ctx.contains("fixed"));
    settle(&c, &check, DONE);
    assert_eq!(
        wf::get_version(&c, "v").unwrap().status,
        "awaiting_acceptance"
    );
    c.execute(
        "UPDATE project_versions SET status='awaiting_release' WHERE id='v'",
        [],
    )
    .unwrap();
    assert!(wf::mark_released(&c, "v", None).is_err());
}

#[test]
fn archive_work_locks_a_wave_to_its_own_group_and_prevents_replay() {
    use crate::groups::archive_work;
    for group in ["g", "h"] {
        let (_file, mut c, g, _) = init(&[]);
        play(&c, &g);
        let r = queued(&c);
        let wave = current(&c, &r.id).unwrap().unwrap().0;
        let before = db::get_setting_str(&c, &key(&wave.id)).unwrap();
        c.execute(
            "UPDATE task_runs SET group_id=?1 WHERE id=?2",
            params![group, r.id],
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        let work = archive_work::inspect(&tx, group).unwrap();
        archive_work::terminate(&tx, group, &work).unwrap();
        let after = db::get_setting_str(&tx, &key(&wave.id)).unwrap();
        if group == "h" {
            assert_eq!(before, after);
        } else {
            assert_ne!(before, after);
            assert!(current(&tx, &r.id).unwrap().is_none());
            assert_eq!(get_wave(&tx, &wave.id).unwrap().status, "paused");
        }
    }
}

#[test]
fn abort_uses_a_new_user_root_and_does_not_expose_terminated_results() {
    let (_f, c, g, _) = init(&[]);
    play(&c, &g);
    for text in [PLAN, "previous private output"] {
        let r = queued(&c);
        settle(&c, &r, text)
    }
    let stopped = queued(&c);
    db::cancel_run_in_tx(&c, &stopped.id).unwrap();
    for r in db::get_runs(&c, "g").unwrap() {
        db::insert_run_event(&c, &r.id, "queue_terminated", "{}").unwrap();
        abandon(&c, &r.id, "stopped").unwrap();
    }
    play(&c, &g);
    let planner = queued(&c);
    assert_ne!(planner.root_message_id, stopped.root_message_id);
    settle(&c, &planner, EXTRA);
    let worker = queued(&c);
    settle(&c, &worker, "current evidence");
    let check = queued(&c);
    let ctx = prompt(&c, &check).unwrap().unwrap();
    assert!(!ctx.contains("previous private output") && ctx.contains("current evidence"));
    settle(&c, &check, DONE);
}

#[test]
fn missing_successor_cannot_rollback_reviewed_delivery_or_replay_it() {
    let (_f, c, g, waves) = init(&[]);
    play(&c, &g);
    let planner = queued(&c);
    settle(&c, &planner, PLAN);
    let first = queued(&c);
    c.execute("UPDATE members SET is_active=0 WHERE id='c'", [])
        .unwrap();
    settle(&c, &first, "accepted first work");
    let state = load(&c, &waves[0]).unwrap().unwrap();
    assert_eq!(state.progress.tasks[0].status, "completed");
    assert!(state.progress.run_id.is_none());
    assert_eq!(get_wave(&c, &waves[0].id).unwrap().status, "paused");
    assert_eq!(db::get_runs(&c, "g").unwrap().len(), 2);
}

#[test]
fn cap_automatic_rounds_and_wait_for_explicit_resume() {
    let (_f, c, g, waves) = init(&[]);
    play(&c, &g);
    let mut state = load(&c, &waves[0]).unwrap().unwrap();
    state.rounds = 32;
    state.save(&c).unwrap();
    for text in [EXTRA, "done", NEXT] {
        let r = queued(&c);
        settle(&c, &r, text)
    }
    let all = wf::list_waves(&c, "v").unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].status, "done");
    assert_eq!(all[1].status, "paused");
    assert!(all[1].summary.contains("32"));
    assert_eq!(db::get_runs(&c, "g").unwrap().len(), 3);
    play(&c, &g);
    assert_eq!(queued(&c).agent_member_id, "a");
}

#[test]
fn second_plan_gets_accepted_title_assignments_and_verdict_but_no_raw_output() {
    let (_file, c, g, _) = init(&[]);
    play(&c, &g);
    for text in [PLAN, "private result", "hidden test results", NEXT] {
        let r = queued(&c);
        settle(&c, &r, text);
    }
    let planner = queued(&c);
    let ctx = prompt(&c, &planner).unwrap().unwrap();
    for expected in ["cache", "create cache", "test cache", "verified"] {
        assert!(ctx.contains(expected), "{ctx}");
    }
    assert!(!ctx.contains("private result") && !ctx.contains("hidden test results"));
}

#[test]
fn changing_admin_then_switching_back_does_not_revive_a_previous_plan() {
    let (_file, c, g, waves) = init(&[]);
    c.execute("UPDATE agent_profiles SET adapter='codex'", [])
        .unwrap();
    play(&c, &g);
    let run = queued(&c);
    crate::groups::admin::set(&c, "g", Some("b")).unwrap();
    crate::groups::admin::set(&c, "g", Some("a")).unwrap();
    settle(&c, &run, PLAN);
    assert_eq!(get_wave(&c, &waves[0].id).unwrap().status, "paused");
    assert_eq!(db::get_runs(&c, "g").unwrap().len(), 1);
}

#[test]
fn offline_after_claim_keeps_wave_result_and_rechecks_successor() {
    for id in ["a", "b", "c"] {
        let (_file, c, g, waves) = init(&["first"]);
        play(&c, &g);
        settle(&c, &queued(&c), PLAN);
        let worker = queued(&c);
        c.execute(
            "UPDATE task_runs SET status='running' WHERE id=?1",
            [&worker.id],
        )
        .unwrap();
        c.execute(
            "UPDATE agent_profiles SET runtime_status='unavailable' WHERE member_id=?1",
            [id],
        )
        .unwrap();
        settle(&c, &worker, "built");
        let wave = wf::get_wave(&c, &waves[0].id).unwrap();
        let state = load(&c, &wave).unwrap().unwrap();
        assert_eq!(state.progress.tasks.first().unwrap().status, "completed");
        if id == "b" {
            assert_eq!(queued(&c).agent_member_id, "c");
        } else {
            assert_eq!(wave.play_state, "paused");
            assert_eq!(db::get_runs(&c, "g").unwrap().len(), 2);
        }
    }
}
