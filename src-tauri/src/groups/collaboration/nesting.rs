//! Forward a fixed question to the next pre-authorized administrator.
//! A child approval starts a new decision in the parent, never a normal chat.
use super::route::LIMIT;
use super::*;
use std::collections::BTreeSet;

pub(super) fn one() -> u8 {
    1
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Route {
    pub parent: Option<String>,
    pub child: Option<String>,
    pub depth: u8,
    pub remaining: Vec<Endpoint>,
    pub forwarded_by: Option<String>,
}
impl Default for Route {
    fn default() -> Self {
        Self {
            parent: None,
            child: None,
            depth: 1,
            remaining: vec![],
            forwarded_by: None,
        }
    }
}

pub(super) fn resolve(
    c: &Connection,
    grant: &Grant,
    request: &protocol::Request,
) -> AppResult<Option<(Endpoint, Route)>> {
    if request.via.len() >= LIMIT as usize
        || (!request.via.is_empty() && grant.destinations.is_none())
    {
        return Ok(None);
    }
    // Resolving a legacy project can initialize its first version. Do not
    // leave that change behind if a later hop is invalid or ambiguous.
    c.execute_batch("SAVEPOINT collab_route")
        .map_err(|e| e.to_string())?;
    let mut visited = BTreeSet::from([grant.source.group.clone()]);
    let mut endpoints = Vec::new();
    for name in std::iter::once(&request.group).chain(request.via.iter()) {
        if let Some(site) = authority::target(c, grant, name)? {
            if visited.insert(site.group.clone()) {
                endpoints.push(site);
                continue;
            }
        }
        c.execute_batch("ROLLBACK TO collab_route; RELEASE collab_route")
            .map_err(|e| e.to_string())?;
        return Ok(None);
    }
    c.execute_batch("RELEASE collab_route")
        .map_err(|e| e.to_string())?;
    let first = endpoints.remove(0);
    Ok(Some((
        first,
        Route {
            remaining: endpoints,
            ..Route::default()
        },
    )))
}

impl Record {
    pub(super) fn can_forward(&self) -> bool {
        self.status == "pending"
            && self.route.depth < LIMIT
            && self.route.child.is_none()
            && self.route.forwarded_by.is_none()
            && !self.route.remaining.is_empty()
    }

    pub(super) fn forward(&mut self, c: &Connection) -> AppResult<()> {
        let (target, remaining) = self.route.remaining.split_first().ok_or("未授权下一站。")?;
        let source = completion::run_by_id(c, &self.target_run)?;
        let grant = Grant::forwarded(c, self, &source)?;
        let request = protocol::Request {
            group: target.group.clone(),
            question: self.request.question.clone(),
            scope: self.request.scope.clone(),
            wait: protocol::yield_mode(),
            via: vec![],
        };
        let route = Route {
            parent: Some(self.id.clone()),
            depth: self.route.depth + 1,
            remaining: remaining.to_vec(),
            ..Route::default()
        };
        let child = Record::start(c, &source, grant, target.clone(), request, route)?;
        self.route.child = Some(child);
        self.route.forwarded_by = Some(source.id);
        self.status = "forwarded".into();
        Ok(())
    }

    pub(super) fn downstream_summary(&self, c: &Connection) -> AppResult<Option<String>> {
        let Some(id) = &self.route.child else {
            return Ok(None);
        };
        let child = load(c, id)?.ok_or("下游协作不存在。")?;
        if child.route.parent.as_ref() != Some(&self.id)
            || child.status != "accepted"
            || self.status != "pending"
            || !self.valid(c).unwrap_or(false)
        {
            return Err("下游协作尚未获准或已失效。".into());
        }
        Ok(child.summary)
    }

    fn resume(&mut self, c: &Connection) -> AppResult<()> {
        self.status = "pending".into();
        self.target_run = enqueue(c, &self.target, &self.question_id)?;
        db::insert_run_event(
            c,
            &self.target_run,
            "collab_request",
            &self.envelope(false)?,
        )?;
        self.save(c)
    }

    fn notify_ancestors(&self, c: &Connection, changed: &str) -> AppResult<Vec<String>> {
        let groups = self.lineage(c)?;
        let prefix = projection::refresh_prefix(changed, self.grant.web);
        for group in &groups {
            if group != changed && group != &self.grant.source.group && group != &self.target.group
            {
                db::set_setting_str(c, &format!("{prefix}{}.{}", self.id, group), group)?;
            }
        }
        Ok(groups)
    }

    pub(super) fn settle(&self, c: &Connection, changed: &str) -> AppResult<Vec<String>> {
        self.persist(c, changed)?;
        if let Some(mut p) = self.parent_record(c)? {
            if p.status == "forwarded" {
                if self.status == "accepted" {
                    p.resume(c)?;
                } else if matches!(self.status.as_str(), "rejected" | "unavailable" | "ended") {
                    // A refusal grants nothing. Do not copy a private reason into
                    // another group, and never create a continuation on failure.
                    for _ in 1..LIMIT {
                        p.status = "unavailable".into();
                        p.save(c)?;
                        let Some(next) = p.parent_record(c)? else {
                            break;
                        };
                        if next.status != "forwarded" {
                            break;
                        }
                        p = next;
                    }
                }
            }
        }
        self.notify_ancestors(c, changed)
    }
}
