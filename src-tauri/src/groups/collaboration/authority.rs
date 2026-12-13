//! An authenticated ordinary dispatch is the only source of a grant.
use super::*;
use crate::{
    groups::{conversation, guide_access, rules},
    workflow,
};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Endpoint {
    pub group: String,
    pub name: String,
    pub agent: String,
    pub member: Option<String>,
    pub version: Option<String>,
    profile: String,
    generation: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Grant {
    pub source: Endpoint,
    pub user: String,
    pub web: bool,
    pub run: String,
    pub root: String,
    content: String,
}

fn hash(input: &str) -> String {
    format!("{:x}", Sha256::digest(input))
}

fn endpoint(
    c: &Connection,
    group: &str,
    agent: &str,
    user: &str,
    web: bool,
) -> AppResult<Option<Endpoint>> {
    let g = db::get_group(c, group)?;
    if g.archived
        || !protocol::plain(&g.name, 128)
        || (!web && guide_access::require_visible(c, group).is_err())
        || !db::user_can_access_group(c, user, group)?
        || !rules::available(c, group, agent)?
    {
        return Ok(None);
    }
    let member:Option<String>=c.query_row(
   "SELECT id FROM members WHERE group_id=?1 AND kind='user' AND is_active=1 AND roster_hidden=0 AND auth_user_id=?2 ORDER BY id LIMIT 1",
   params![group,user],|r|r.get(0)).optional().map_err(|e|e.to_string())?;
    let profile:Option<String>=c.query_row(
   "SELECT json_array(m.kind,p.adapter,p.executable_path,p.workspace_path,p.model,p.api_url,g.workspace_path,g.admin_member_id,g.group_kind,g.is_system)
    FROM members m JOIN groups g ON g.id=m.group_id LEFT JOIN agent_profiles p ON p.member_id=m.id
    WHERE m.id=?1 AND g.id=?2 AND (p.member_id IS NOT NULL OR m.kind='chatbot')
    AND COALESCE(p.runtime_status,'') NOT IN ('unavailable','disabled','missing')",
   params![agent,group],|r|r.get(0)).optional().map_err(|e|e.to_string())?;
    let Some(profile) = profile else {
        return Ok(None);
    };
    let version = if g.group_kind == "project" && !g.is_system {
        let Ok(Some(v)) = workflow::versions::current(c, group) else {
            return Ok(None);
        };
        Some(v)
    } else {
        None
    };
    Ok(Some(Endpoint {
        group: g.id,
        name: g.name,
        member,
        agent: agent.into(),
        profile: hash(&profile),
        version,
        generation: workflow::approval::generation(c, group)?,
    }))
}

fn source(c: &Connection, r: &TaskRun, user: &str, web: bool) -> AppResult<Option<Grant>> {
    if r.depth != 0 || r.parent_run_id.is_some() || workflow::ask::followup(c, &r.id)? {
        return Ok(None);
    }
    let row:Option<(String,String)>=c.query_row(
   "SELECT m.sender_member_id,m.content FROM task_runs r JOIN messages m ON m.id=r.root_message_id AND m.group_id=r.group_id
    JOIN members u ON u.id=m.sender_member_id AND u.group_id=m.group_id JOIN users a ON a.id=u.auth_user_id
    WHERE r.id=?1 AND r.group_id=?2 AND r.agent_member_id=?3 AND m.id=?4 AND u.auth_user_id=?5
      AND u.kind='user' AND u.is_active=1 AND u.roster_hidden=0 AND m.parent_run_id IS NULL AND m.status='completed'
      AND NOT EXISTS(SELECT 1 FROM run_events WHERE run_id=r.id AND kind IN
      ('queue_terminated','retry_of','queue_instruction','delegated','delegation_summary','review_request','review_decision',
       'review_rework','wave_step','version_precheck','collab_request','collab_result'))",
   params![r.id,r.group_id,r.agent_member_id,r.root_message_id,user],|row|Ok((row.get(0)?,row.get(1)?))).optional().map_err(|e|e.to_string())?;
    let Some((member, content)) = row else {
        return Ok(None);
    };
    let Some(endpoint) = endpoint(c, &r.group_id, &r.agent_member_id, user, web)? else {
        return Ok(None);
    };
    if endpoint.member.as_deref() != Some(&member)
        || conversation::version(c, &r.group_id, &r.id)? != endpoint.version
    {
        return Ok(None);
    }
    Ok(Some(Grant {
        source: endpoint,
        user: user.into(),
        web,
        run: r.id.clone(),
        root: r.root_message_id.clone(),
        content: hash(&content),
    }))
}

pub(crate) fn grant(c: &Connection, id: &str, user: Option<&str>) -> AppResult<()> {
    let r = completion::run_by_id(c, id)?;
    if let Some(grant) = source(c, &r, user.unwrap_or("seed-user-root"), user.is_some())? {
        db::insert_run_event(
            c,
            id,
            "collab_grant",
            &serde_json::to_string(&grant).map_err(|e| e.to_string())?,
        )?;
    }
    Ok(())
}

pub(super) fn granted(c: &Connection, r: &TaskRun) -> AppResult<Option<Grant>> {
    let Some(grant) =
        event(c, &r.id, "collab_grant")?.and_then(|raw| serde_json::from_str::<Grant>(&raw).ok())
    else {
        return Ok(None);
    };
    if source(c, r, &grant.user, grant.web)?.as_ref() != Some(&grant) {
        return Ok(None);
    }
    Ok(Some(grant))
}

// Names used as part of a longer ASCII identifier do not designate a
// group. Chinese prose can adjoin a name without a word separator.
fn named(content: &str, name: &str) -> bool {
    let token = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-');
    !name.is_empty()
        && content.match_indices(name).any(|(offset, _)| {
            let edge = |first: Option<char>, second: Option<char>| {
                !(first.is_some_and(token) && second.is_some_and(token))
            };
            edge(content[..offset].chars().next_back(), name.chars().next())
                && edge(
                    name.chars().next_back(),
                    content[offset + name.len()..].chars().next(),
                )
        })
}

fn addressed(c: &Connection, grant: &Grant, group: &str) -> AppResult<bool> {
    let content: String = c
        .query_row(
            "SELECT content FROM messages WHERE id=?1 AND group_id=?2",
            params![grant.root, grant.source.group],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    let mut statement = c
        .prepare(
            "SELECT id,name FROM groups WHERE archived=0 AND (instr(?1,id)>0 OR instr(?1,name)>0)",
        )
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map([&content], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    let mut aliases = Vec::new();
    for row in rows {
        let (id, name) = row.map_err(|e| e.to_string())?;
        if !db::user_can_access_group(c, &grant.user, &id)?
            || (!grant.web && guide_access::require_visible(c, &id).is_err())
        {
            continue;
        }
        for alias in [id.clone(), name] {
            if named(&content, &alias) {
                aliases.push((id.clone(), alias));
            }
        }
    }
    // Do not let a model disambiguate duplicate names by picking an ID,
    // or select a shorter name contained in the one the user wrote.
    Ok(aliases.iter().any(|(id, label)| {
        id == group
            && !aliases
                .iter()
                .any(|(other, name)| id != other && name.contains(label))
    }))
}

pub(super) fn target(c: &Connection, grant: &Grant, name: &str) -> AppResult<Option<Endpoint>> {
    let mut statement = c
        .prepare("SELECT id,admin_member_id FROM groups WHERE archived=0 AND (name=?1 OR id=?1)")
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map([name], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })
        .map_err(|e| e.to_string())?;
    let mut found = None;
    for row in rows {
        let (id, agent) = row.map_err(|e| e.to_string())?;
        if !db::user_can_access_group(c, &grant.user, &id)?
            || (!grant.web && guide_access::require_visible(c, &id).is_err())
        {
            continue;
        }
        if found.is_some() {
            return Ok(None);
        }
        found = Some((id, agent));
    }
    let Some((group, Some(agent))) = found else {
        return Ok(None);
    };
    if group == grant.source.group || !rules::available(c, &group, &agent)? {
        return Ok(None);
    }
    if !addressed(c, grant, &group)? {
        return Ok(None);
    }
    workflow::versions::ensure_initial(c, &group)?;
    endpoint(c, &group, &agent, &grant.user, grant.web)
}

impl Record {
    pub(super) fn valid(&self, c: &Connection) -> AppResult<bool> {
        let source = completion::run_by_id(c, &self.grant.run)?;
        if !approved(c, &source)?
            || source.output_message_id.as_ref() != Some(&self.output)
            || self.target.group == self.grant.source.group
            || granted(c, &source)?.as_ref() != Some(&self.grant)
            || event(c, &source.id, "collab_sent")?.as_deref() != Some(&self.id)
            || protocol::request(&completion::final_output(c, &source)?).as_ref()
                != Some(&self.request)
            || endpoint(
                c,
                &self.target.group,
                &self.target.agent,
                &self.grant.user,
                self.grant.web,
            )?
            .as_ref()
                != Some(&self.target)
            || db::get_group(c, &self.target.group)?
                .admin_member_id
                .as_ref()
                != Some(&self.target.agent)
        {
            return Ok(false);
        }
        let request = completion::run_by_id(c, &self.target_run)?;
        let question:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1 AND group_id=?2 AND sender_member_id=?3
       AND content=?4 AND parent_run_id IS NULL AND status='completed')",
       params![self.question_id,self.target.group,self.target.member.as_ref().unwrap_or(&self.target.agent),self.question()],|r|r.get(0)).map_err(|e|e.to_string())?;
        if !question || !self.matches(c, &request, false)? {
            return Ok(false);
        }
        if self.status == "accepted" {
            let Some(id) = &self.followup else {
                return Ok(false);
            };
            if !approved(c, &request)?
                || !self.matches(c, &completion::run_by_id(c, id)?, true)?
                || event(c, &request.id, "collab_answer")?.as_ref() != Some(&self.envelope(true)?)
            {
                return Ok(false);
            }
            return Ok(
                matches!(protocol::decision(&completion::final_output(c,&request)?,&self.id),
           Some(protocol::Decision::Share(ref s)) if Some(s)==self.summary.as_ref()),
            );
        }
        Ok(true)
    }
    fn matches(&self, c: &Connection, r: &TaskRun, reply: bool) -> AppResult<bool> {
        let (site, root, kind) = if reply {
            (&self.grant.source, &self.grant.root, "collab_result")
        } else {
            (&self.target, &self.question_id, "collab_request")
        };
        Ok(r.parent_run_id.is_none()&&r.depth==0&&r.group_id==site.group&&r.agent_member_id==site.agent
       &&r.root_message_id==*root&&conversation::version(c,&site.group,&r.id)?==site.version
       &&event(c,&r.id,kind)?.as_ref()==Some(&self.envelope(reply)?)
       &&event(c,&r.id,"user_dispatch")?.is_some()
       && !c.query_row("SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind IN
          ('retry_of','queue_terminated','queue_instruction','delegated','review_rework','collab_grant'))", [&r.id],|r|r.get::<_,bool>(0)).map_err(|e|e.to_string())?)
    }
}

pub(super) fn approved(c: &Connection, r: &TaskRun) -> AppResult<bool> {
    c.query_row("SELECT EXISTS(SELECT 1 FROM task_runs t JOIN messages m ON m.id=t.output_message_id
     AND m.parent_run_id=t.id AND m.group_id=t.group_id AND m.sender_member_id=t.agent_member_id
     WHERE t.id=?1 AND t.status='completed' AND (t.review_status IS NULL OR t.review_status='approved') AND m.status='completed')",
     [&r.id],|row|row.get(0)).map_err(|e|e.to_string())
}
