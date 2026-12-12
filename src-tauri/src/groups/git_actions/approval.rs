//! A manager approves a single prepared operation, independent of output review.
//! The journal stores only the digest and actor, never credentials or URLs.
use super::*;
use sha2::{Digest, Sha256};

pub(super) const WAITING: &str = "awaitingApproval";
pub(super) const UNKNOWN: &str = "推送结果不确定，请先在远端核对。面板不会自动联网或重推。";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Permit {
    actor: String,
    digest: String,
}

impl Operation {
    pub(super) fn preview(&self) -> Option<agent::Approval> {
        let p = self.prepared.as_ref()?;
        if self.request != p.request {
            return None;
        }
        let a = p.approval()?;
        let valid = match &self.request {
            Request::Push { target } => {
                target == &a.target_branch && a.target_sha.is_none() && a.destination.is_some()
            }
            Request::Merge { target } => {
                target == &a.target_branch && a.target_sha.is_some() && a.destination.is_none()
            }
            _ => false,
        };
        (valid && a.workspace_path == self.grant.workspace).then_some(a)
    }

    pub(super) fn await_approval(&mut self, restart: bool) -> AppResult<()> {
        self.preview().ok_or(INVALID)?;
        self.ticket = db::id();
        self.permit = None;
        self.status = WAITING.into();
        self.checking = false;
        self.retry = false;
        self.reason = if restart {
            "重启后原批准已失效，请重新核对并批准。"
        } else {
            "等待管理者单独批准本次 Git 操作。"
        }
        .into();
        Ok(())
    }

    fn permission(&self, actor: &str) -> AppResult<Permit> {
        self.preview().ok_or(INVALID)?;
        let payload = encode(&(
            &self.id,
            &self.ticket,
            &self.grant,
            &self.output,
            &self.request,
            &self.prepared,
            actor,
        ))?;
        Ok(Permit {
            actor: actor.to_owned(),
            digest: format!("{:x}", Sha256::digest(payload.as_bytes())),
        })
    }

    fn recorded(&self, c: &Connection, kind: &str, body: &str) -> AppResult<bool> {
        c.query_row(
            "SELECT EXISTS(SELECT 1 FROM run_events WHERE run_id=?1 AND kind=?2 AND payload=?3)",
            params![self.grant.run, kind, body],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())
    }

    pub(super) fn attempted(&self, c: &Connection) -> AppResult<bool> {
        let Some(permit) = &self.permit else {
            return Ok(false);
        };
        self.recorded(c, "git_attempt", &permit.digest)
    }

    pub(super) fn require_approval(&self, c: &Connection) -> AppResult<()> {
        if !self.request.needs_approval() {
            return Ok(());
        }
        let permit = self.permit.as_ref().ok_or(INVALID)?;
        if !manage(c, &self.grant.group, Some(&permit.actor)).unwrap_or(false)
            || self.permission(&permit.actor)? != *permit
            || !self.recorded(c, "git_approved", &encode(permit)?)?
            || self.attempted(c)?
        {
            return Err("本次批准已失效，请重新核对。".into());
        }
        Ok(())
    }

    // This callback runs after Git's local checks and before either updating
    // a locked reference or allowing the first network command to start.
    pub(super) fn before_write(&self, c: &Connection) -> AppResult<()> {
        if !self.request.needs_approval() {
            return Ok(());
        }
        self.require_approval(c)?;
        db::insert_run_event(
            c,
            &self.grant.run,
            "git_attempt",
            &self.permit.as_ref().ok_or(INVALID)?.digest,
        )
    }

    pub(super) fn decision(&mut self, c: &Connection, actor: &str, choice: &str) -> AppResult<()> {
        if self.status != WAITING || !self.request.needs_approval() || self.permit.is_some() {
            return Err(INVALID.into());
        }
        match choice {
            "approve" if authorization::valid(c, self)? => {
                let permit = self.permission(actor)?;
                db::insert_run_event(c, &self.grant.run, "git_approved", &encode(&permit)?)?;
                self.permit = Some(permit);
                self.status = "queued".into();
                self.reason = "已单次批准，等待执行。".into();
            }
            "reject" => {
                self.status = "rejected".into();
                self.reason = "管理者已拒绝本次 Git 操作。".into();
                if authorization::valid(c, self).unwrap_or(false) {
                    authorization::followup(
                        c,
                        self,
                        "管理者已拒绝本次 Git 操作。请告知用户未执行，勿再发起 Git 操作。",
                    )?;
                }
            }
            _ => return Err(INVALID.into()),
        }
        Ok(())
    }
}
