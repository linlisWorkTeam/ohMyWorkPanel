use super::*;

fn phase(s: &State) -> &'static str {
    match s.progress.stage.as_str() {
        "work" => "develop",
        "check" => "verify",
        "done" => "summary",
        _ => "assign",
    }
}

fn checkpoint(c: &Connection, s: &State) -> AppResult<()> {
    c.execute(
        "UPDATE waves SET phase=?1,summary=?2,updated_at=?3 WHERE id=?4 AND version_id=?5 AND group_id=?6",
        params![phase(s),s.progress.reason,db::now(),s.progress.wave_id,s.version,s.group]
    ).map_err(|e|e.to_string())?;
    s.save(c)
}

fn pause(c: &Connection, s: &mut State, reason: &str) -> AppResult<()> {
    s.progress.reason = reason.chars().take(2000).collect();
    c.execute(
        "UPDATE waves SET status='paused',play_state='paused' WHERE id=?1 AND status NOT IN ('done','skipped')",
        [&s.progress.wave_id]).map_err(|e|e.to_string())?;
    checkpoint(c, s)
}

fn replan(s: &mut State) {
    s.progress.run_id = None;
    s.progress.stage = "plan".into();
    s.progress.tasks.retain(|t| t.status == "completed");
    s.verdict = None;
}

pub(crate) fn abandon(c: &Connection, id: &str, reason: &str) -> AppResult<()> {
    if let Some((_, mut s)) = current(c, id)? {
        replan(&mut s);
        // A terminal queue action closes its demand. A new explicit start
        // must use a new authenticated user message.
        s.root = None;
        s.offset = s.progress.tasks.len();
        s.last = id.into();
        pause(c, &mut s, reason)?;
    }
    Ok(())
}

fn enqueue(c: &Connection, g: &Group, s: &mut State) -> AppResult<String> {
    let w = get_wave(c, &s.progress.wave_id)?;
    let (agent, instruction) = match s.progress.stage.as_str() {
        "plan" => (
            s.admin.clone(),
            format!("请根据最新路线图规划第 {} 轮任务。", w.idx),
        ),
        "check" => (
            s.admin.clone(),
            format!("请验收第 {} 轮已经完成的全部任务。", w.idx),
        ),
        "work" => {
            let t = s.task()?;
            (t.member_id.clone(), t.instruction.clone())
        }
        _ => return Err(STALE.into()),
    };
    if g.admin_member_id.as_ref() != Some(&s.admin)
        || !available(c, &g.id, &s.admin)?
        || !available(c, &g.id, &agent)?
    {
        return Err(STALE.into());
    }
    let id = access::enqueue_step(
        c,
        g,
        &s.owner,
        &s.version,
        &agent,
        &instruction,
        s.root.as_deref(),
    )?;
    if s.root.is_none() {
        s.root = Some(run_by_id(c, &id)?.root_message_id);
    }
    mark(c, s, &id)?;
    if s.progress.stage == "work" {
        let item = s.task()?;
        item.run_id = Some(id.clone());
        item.status = "queued".into();
    }
    s.progress.run_id = Some(id.clone());
    checkpoint(c, s)?;
    Ok(id)
}

pub(crate) fn start(c: &Connection, g: &Group, sender: &str, w: &Wave) -> AppResult<String> {
    let wave = versions::require_wave(c, &w.id)?;
    require_first(c, &wave)?;
    if wave.group_id != g.id || wave.version_id != w.version_id || wave.play_state != "playing" {
        return Err(STALE.into());
    }
    let group = db::get_group(c, &w.group_id)?;
    let admin = group.admin_member_id.as_deref().ok_or(STALE)?;
    access::require_step_owner(c, &group, sender)?;
    let mut s = load(c, &wave)?.unwrap_or_else(|| State::new(&wave, sender, admin));
    if let Some(id) = &s.progress.run_id {
        // Already enqueued, under review or waiting for a queue decision.
        // The scheduler will pick up an existing queued run after resume.
        return Ok(id.clone());
    }
    if s.root.is_none() {
        s.owner = sender.into();
        s.admin = admin.into();
    }
    access::require_step_owner(c, &group, &s.owner)?;
    let generation = approval::generation(c, &group.id)?;
    if s.admin != admin || generation != s.generation {
        replan(&mut s);
        s.admin = admin.into();
    }
    s.generation = generation;
    s.rounds = 1;
    if s.verdict.is_some() {
        return advance(c, &group, &mut s);
    }
    enqueue(c, &group, &mut s)
}

fn fingerprint(c: &Connection, version: &str) -> AppResult<()> {
    approval::record(
        c,
        &super::super::get_version(c, version)?,
        &list_waves(c, version)?,
    )
}

fn advance(c: &Connection, g: &Group, s: &mut State) -> AppResult<String> {
    let check = s.verdict.take().ok_or(STALE)?;
    let w = get_wave(c, &s.progress.wave_id)?;
    require_first(c, &w)?;
    s.progress.stage = "done".into();
    s.progress.reason = check.reason;
    c.execute(
        "UPDATE waves SET status='done',play_state='paused' WHERE id=?1",
        [&w.id],
    )
    .map_err(|e| e.to_string())?;
    checkpoint(c, s)?;
    let reserved = list_waves(c, &s.version)?
        .into_iter()
        .find(|v| !matches!(v.status.as_str(), "done" | "skipped"));
    let next = if let Some(next) = reserved {
        next
    } else if check.decision == "next" {
        let id = db::id();
        let idx: i64 = c
            .query_row(
                "SELECT MAX(idx)+1 FROM waves WHERE version_id=?1",
                [&s.version],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        c.execute(
            "INSERT INTO waves(id,version_id,group_id,idx,title,status,created_at,updated_at)
                VALUES(?1,?2,?3,?4,?5,'pending',?6,?6)",
            params![id, s.version, s.group, idx, placeholder(idx), db::now()],
        )
        .map_err(|e| e.to_string())?;
        fingerprint(c, &s.version)?;
        get_wave(c, &id)?
    } else {
        c.execute(
            "UPDATE project_versions SET status='awaiting_acceptance',updated_at=?1 WHERE id=?2",
            params![db::now(), s.version],
        )
        .map_err(|e| e.to_string())?;
        super::super::acceptance::automatic(c, g, &s.version, &s.owner)?;
        return Ok(s.last.clone());
    };
    let mut state = State::new(&next, &s.owner, &s.admin);
    state.root = s.root.clone();
    state.generation = s.generation.clone();
    state.rounds = s.rounds + 1;
    state.last = s.last.clone();
    if state.rounds > 32 {
        pause(c, &mut state, "已达到连续 32 轮上限，请确认是否继续。")?;
        return Ok(s.last.clone());
    }
    c.execute(
        "UPDATE waves SET status='running',play_state='playing' WHERE id=?1",
        [&next.id],
    )
    .map_err(|e| e.to_string())?;
    enqueue(c, g, &mut state)
}

// Commit the reviewed result even if the next planned member disappeared.
// Roll back only a partially enqueued successor.
fn follow(c: &Connection, g: &Group, s: &mut State) -> AppResult<()> {
    checkpoint(c, s)?;
    if get_wave(c, &s.progress.wave_id)?.play_state != "playing" {
        return Ok(());
    }
    c.execute_batch("SAVEPOINT wave_follow")
        .map_err(|e| e.to_string())?;
    let mut next = s.clone();
    let result = if next.verdict.is_some() {
        advance(c, g, &mut next)
    } else {
        enqueue(c, g, &mut next)
    };
    if let Err(error) = result {
        c.execute_batch("ROLLBACK TO wave_follow; RELEASE wave_follow")
            .map_err(|e| e.to_string())?;
        if s.progress.stage == "work" {
            replan(s)
        }
        pause(c, s, &error)
    } else {
        c.execute_batch("RELEASE wave_follow")
            .map_err(|e| e.to_string())
    }
}

pub(crate) fn publish(c: &Connection, run: &TaskRun, text: &str) -> AppResult<bool> {
    if !marked(c, &run.id)? {
        return Ok(false);
    }
    let Some((w, mut s)) = current(c, &run.id)? else {
        return Ok(true);
    };
    let actual = run_by_id(c, &run.id)?;
    if !approved_output(&actual) {
        return Ok(true);
    }
    let Ok(g) = verify(c, &s, &actual) else {
        abandon(c, &run.id, STALE)?;
        return Ok(true);
    };
    if protocol::output(c, &actual).as_deref() != Ok(text) {
        abandon(c, &run.id, "交付消息已失效，请检查后继续。")?;
        return Ok(true);
    }
    s.sync_task(c, &actual)?;
    s.last = run.id.clone();
    s.progress.run_id = None;
    match s.progress.stage.as_str() {
        "plan" => match protocol::plan(c, &s, text) {
            Ok(plan) => {
                if w.title == placeholder(w.idx) {
                    c.execute(
                        "UPDATE waves SET title=?1 WHERE id=?2",
                        params![plan.title.trim(), w.id],
                    )
                    .map_err(|e| e.to_string())?;
                    fingerprint(c, &s.version)?;
                }
                s.progress
                    .tasks
                    .extend(plan.tasks.into_iter().map(|a| Work {
                        member_id: a.member_id,
                        instruction: a.instruction,
                        status: "pending".into(),
                        run_id: None,
                    }));
                s.progress.reason.clear();
                s.progress.stage = "work".into();
            }
            Err(e) => {
                pause(c, &mut s, &e)?;
                return Ok(true);
            }
        },
        "work" => {
            if let Err(e) = protocol::work(text) {
                replan(&mut s);
                pause(c, &mut s, &e)?;
                return Ok(true);
            }
            s.task()?.status = "completed".into();
            if s.progress.tasks.iter().all(|t| t.status == "completed") {
                s.progress.stage = "check".into()
            }
        }
        "check" => match protocol::check(text) {
            Ok(check) if check.decision == "reject" => {
                replan(&mut s);
                pause(c, &mut s, &check.reason)?;
                return Ok(true);
            }
            Ok(check) => {
                s.progress.reason = check.reason.clone();
                s.verdict = Some(check);
            }
            Err(e) => {
                pause(c, &mut s, &e)?;
                return Ok(true);
            }
        },
        _ => return Ok(true),
    }
    follow(c, &g, &mut s)?;
    Ok(true)
}
