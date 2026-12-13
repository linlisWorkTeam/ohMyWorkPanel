//! Validate the original dispatch and each intervening disclosure. Every
//! walk is bounded, even if a persisted link is damaged or self-referential.
use super::*;
use std::collections::BTreeSet;

pub(super) const LIMIT: u8 = 3;
const INVALID: &str = "协作授权链已失效。";

impl Record {
    pub(super) fn parent_record(&self, c: &Connection) -> AppResult<Option<Record>> {
        let Some(id) = &self.route.parent else {
            return Ok(None);
        };
        // Retire a broken child locally. Never follow an unrelated parent
        // when cancelling. The authorization walk still requires a true root.
        Ok(load(c, id)?.filter(|parent| {
            parent.route.child.as_ref() == Some(&self.id)
                && parent.route.depth.checked_add(1) == Some(self.route.depth)
                && (2..=LIMIT).contains(&self.route.depth)
        }))
    }

    // Follow only adjacent, reciprocal links. Request IDs supplied by a model
    // can never pick a different parent or recipient.
    pub(super) fn chain(&self, c: &Connection) -> AppResult<Vec<Record>> {
        let mut parents = vec![load(c, &self.id)?.ok_or(INVALID)?];
        while let Some(parent) = parents.last().unwrap().parent_record(c)? {
            if parents.len() >= LIMIT as usize {
                return Err(INVALID.into());
            }
            parents.push(parent);
        }
        parents.reverse();
        if parents[0].route.depth != 1 || parents[0].route.parent.is_some() {
            return Err(INVALID.into());
        }
        while let Some(id) = parents.last().unwrap().route.child.as_ref() {
            if parents.len() >= LIMIT as usize {
                return Err(INVALID.into());
            }
            let child = load(c, id)?.ok_or(INVALID)?;
            if child.route.parent.as_ref() != Some(&parents.last().unwrap().id)
                || child.route.depth as usize != parents.len() + 1
            {
                return Err(INVALID.into());
            }
            parents.push(child);
        }
        Ok(parents)
    }

    pub(super) fn valid_origin(
        &self,
        c: &Connection,
        parent: Option<&Record>,
        source: &TaskRun,
    ) -> AppResult<bool> {
        let text = completion::final_output(c, source)?;
        let Some(parent) = parent else {
            return Ok(self.route.parent.is_none()
                && authority::granted(c, source)?.as_ref() == Some(&self.grant)
                && protocol::request(&text).as_ref() == Some(&self.request));
        };
        Ok(self.route.parent.as_ref() == Some(&parent.id)
            && parent.route.forwarded_by.as_ref() == Some(&source.id)
            && source.group_id == parent.target.group
            && source.agent_member_id == parent.target.agent
            && source.root_message_id == parent.question_id
            && source.parent_run_id.is_none()
            && source.depth == 0
            && self.grant == Grant::forwarded(c, parent, source)?
            && matches!(
                protocol::decision(&text, &parent.id),
                Some(protocol::Decision::Forward)
            )
            && self.request.group == self.target.group
            && self.request.via.is_empty()
            && self.request.wait == "yield"
            && self.request.scope == parent.request.scope
            && self.request.question == parent.request.question
            && parent.route.remaining.first() == Some(&self.target)
            && parent.route.remaining.get(1..) == Some(self.route.remaining.as_slice()))
    }

    fn valid_route(&self, c: &Connection) -> AppResult<bool> {
        let mut visited = BTreeSet::from([&self.grant.source.group, &self.target.group]);
        if self.request.via.len() != self.route.remaining.len()
            || self.request.via.len() >= LIMIT as usize
            || (!self.request.via.is_empty() && self.grant.destinations.is_none())
        {
            return Ok(false);
        }
        for (alias, site) in self.request.via.iter().zip(&self.route.remaining) {
            if !visited.insert(&site.group)
                || (alias != &site.name && alias != &site.group)
                || db::get_group(c, &site.group)?.admin_member_id.as_ref() != Some(&site.agent)
                || authority::endpoint(
                    c,
                    &site.group,
                    &site.agent,
                    &self.grant.user,
                    self.grant.web,
                    false,
                )?
                .as_ref()
                    != Some(site)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn valid(&self, c: &Connection) -> AppResult<bool> {
        if self.route.parent.is_none() && self.route.child.is_none() {
            return Ok(self.route.depth == 1 && self.valid_route(c)? && self.valid_hop(c, None)?);
        }
        let chain = self.chain(c)?;
        // A downstream queued request must never regain authorization after
        // an ancestor was retired and its group later restored. Retain terminal
        // cards, including the original rejection, as historical records.
        if matches!(
            self.status.as_str(),
            "pending" | "retrying" | "forwarded" | "manual"
        ) && chain
            .iter()
            .any(|r| matches!(r.status.as_str(), "unavailable" | "ended"))
        {
            return Ok(false);
        }
        if !chain[0].valid_route(c)? {
            return Ok(false);
        }
        let mut parent = None;
        for r in &chain {
            if !r.valid_hop(c, parent)? {
                return Ok(false);
            }
            parent = Some(r);
        }
        Ok(true)
    }

    pub(super) fn lineage(&self, c: &Connection) -> AppResult<Vec<String>> {
        let mut groups =
            BTreeSet::from([self.grant.source.group.clone(), self.target.group.clone()]);
        let mut parent = self.parent_record(c)?;
        for _ in 1..LIMIT {
            let Some(p) = parent else { break };
            groups.insert(p.grant.source.group.clone());
            parent = p.parent_record(c)?;
        }
        Ok(groups.into_iter().collect())
    }

    pub(super) fn holds_slot(&self, c: &Connection) -> AppResult<bool> {
        if self.request.wait != "hold"
            || !matches!(self.status.as_str(), "pending" | "retrying" | "forwarded")
            || !self.valid(c).unwrap_or(false)
        {
            return Ok(false);
        }
        if self.status != "forwarded" {
            return Ok(true);
        }
        let chain = self.chain(c)?;
        Ok(chain.iter().all(|r| {
            matches!(
                r.status.as_str(),
                "pending" | "forwarded" | "retrying" | "accepted"
            )
        }))
    }
}
