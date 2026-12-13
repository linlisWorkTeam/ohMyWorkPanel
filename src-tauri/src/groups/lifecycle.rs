//! Preview and apply use the same work inventory. Never hold a database
//! transaction while a person decides, or signal a worker before commit.
use super::{
    archive_work::{self, Work},
    guide_access, profile,
};
use crate::{
    auth::{SessionError, WebSession},
    db,
    models::Group,
};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
};

#[derive(Debug)]
pub(crate) enum Error {
    Session(SessionError),
    Denied,
    Changed,
    Blocked,
    Storage,
}

impl Error {
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::Session(_) => "无法验证当前会话。",
            Self::Denied => "无权归档或恢复该群。",
            Self::Changed => "群内工作或确认已变化，请重新预览后再确认。",
            Self::Blocked => "群内有暂时不能中断的工作，请稍后重试。",
            Self::Storage => "群归档操作失败。",
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    group_id: String,
    archived: bool,
    running: usize,
    queued: usize,
    waiting: usize,
    goals: usize,
    confirmation: Option<String>,
    blocked_reason: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Confirmation {
    exp: i64,
    fingerprint: String,
}

// A process-local signing key deliberately expires open dialogs on restart.
// No session digest or work identifiers are exposed in the signed payload.
fn key() -> &'static [u8; 32] {
    static KEY: OnceLock<[u8; 32]> = OnceLock::new();
    KEY.get_or_init(|| {
        use rand_core::RngCore;
        let mut key = [0u8; 32];
        rand_core::OsRng.fill_bytes(&mut key);
        key
    })
}

pub(super) fn sign(fingerprint: String, exp: i64) -> Result<String, Error> {
    encode(
        &Header::default(),
        &Confirmation { exp, fingerprint },
        &EncodingKey::from_secret(key()),
    )
    .map_err(|_| Error::Storage)
}

pub(super) fn matches_confirmation(token: &str, fingerprint: &str) -> bool {
    let mut validation = Validation::default();
    validation.leeway = 0;
    token.len() <= 1024
        && decode::<Confirmation>(token, &DecodingKey::from_secret(key()), &validation)
            .is_ok_and(|decoded| decoded.claims.fingerprint == fingerprint)
}

struct Snapshot {
    current: bool,
    work: Work,
    fingerprint: Option<String>,
}

fn inspect(
    tx: &Transaction<'_>,
    session: Option<&WebSession>,
    id: &str,
    archived: bool,
) -> Result<Snapshot, Error> {
    if let Some(session) = session {
        session.check(tx).map_err(Error::Session)?;
    }
    let actor = session.map(|s| s.claims.sub.as_str());
    if !profile::can_manage(tx, actor, id).map_err(|_| Error::Storage)? {
        return Err(Error::Denied);
    }
    guide_access::require_mutable(tx, id).map_err(|_| Error::Denied)?;
    let current = db::get_group(tx, id).map_err(|_| Error::Storage)?.archived;
    let work = archive_work::inspect(tx, id).map_err(|_| Error::Storage)?;
    let fingerprint = if work.blocked_reason.is_some()
        || (work.running.is_empty()
            && work.queued.is_empty()
            && work.waiting.is_empty()
            && work.goals.is_empty())
    {
        None
    } else {
        let binding = session.map(WebSession::session_binding);
        let snapshot = serde_json::to_vec(&(actor, binding, id, current, archived, &work))
            .map_err(|_| Error::Storage)?;
        Some(format!("{:x}", Sha256::digest(snapshot)))
    };
    Ok(Snapshot {
        current,
        work,
        fingerprint,
    })
}

pub(crate) fn preview(
    conn: &mut Connection,
    session: Option<&WebSession>,
    id: &str,
    archived: bool,
) -> Result<Preview, Error> {
    let tx = conn.transaction().map_err(|_| Error::Storage)?;
    let Snapshot {
        work, fingerprint, ..
    } = inspect(&tx, session, id, archived)?;
    let confirmation = fingerprint
        .map(|digest| sign(digest, chrono::Utc::now().timestamp() + 300))
        .transpose()?;
    Ok(Preview {
        group_id: id.to_owned(),
        archived,
        running: work.running.len(),
        queued: work.queued.len(),
        waiting: work.waiting.len(),
        goals: work.goals.len(),
        confirmation,
        blocked_reason: work.blocked_reason,
    })
}

pub(crate) struct Applied {
    pub group: Group,
    running: Vec<String>,
}

impl Applied {
    pub(crate) fn signal(self, cancellations: &Mutex<HashMap<String, Arc<AtomicBool>>>) -> Group {
        let tokens = cancellations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for id in self.running {
            if let Some(token) = tokens.get(&id) {
                token.store(true, Ordering::SeqCst);
            }
        }
        self.group
    }
}

pub(crate) fn apply(
    conn: &Connection,
    session: Option<&WebSession>,
    id: &str,
    archived: bool,
    confirmation: Option<&str>,
) -> Result<Applied, Error> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|_| Error::Storage)?;
    let Snapshot {
        current,
        work,
        fingerprint,
    } = inspect(&tx, session, id, archived)?;
    if work.blocked_reason.is_some() {
        return Err(Error::Blocked);
    }
    match (fingerprint, confirmation) {
        (None, None) => {}
        (Some(expected), Some(token)) if matches_confirmation(token, &expected) => {
            if current == archived {
                return Err(Error::Changed);
            }
        }
        _ => return Err(Error::Changed),
    }
    if current != archived {
        // Queue order and unconsumed Git previews can outlive the last run.
        archive_work::terminate(&tx, id, &work).map_err(|_| Error::Storage)?;
    }
    if current != archived
        && tx
            .execute(
                "UPDATE groups SET archived=?1 WHERE id=?2 AND COALESCE(archived,0)=?3",
                params![archived, id, current],
            )
            .map_err(|_| Error::Storage)?
            != 1
    {
        return Err(Error::Storage);
    }
    let group = db::get_group(&tx, id).map_err(|_| Error::Storage)?;
    if group.archived != archived {
        return Err(Error::Storage);
    }
    tx.commit().map_err(|_| Error::Storage)?;
    Ok(Applied {
        group,
        running: work.running,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_archive_retires_only_its_own_queue_order() {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
             VALUES('idle','G','.','owner',1);",
        )
        .unwrap();
        db::set_setting_str(&conn, "queue.order.idle", "{}").unwrap();
        db::set_setting_str(&conn, "queue.order.other", "{}").unwrap();
        apply(&conn, None, "idle", true, None).unwrap();
        assert!(db::get_setting_str(&conn, "queue.order.idle")
            .unwrap()
            .is_none());
        assert!(db::get_setting_str(&conn, "queue.order.other")
            .unwrap()
            .is_some());
    }

    #[test]
    fn desktop_archive_checks_expiry_and_legacy_entry_never_stops_a_job() {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at)
                VALUES('g','G','.','owner',1);
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
                VALUES('owner','g','user','Owner','','',1),('agent','g','agent','Agent','','',1);
             INSERT INTO messages(id,group_id,sender_member_id,content,status,created_at)
                VALUES('m','g','owner','history','completed',1);
             INSERT INTO task_runs(id,group_id,root_message_id,agent_member_id,depth,status,created_at)
                VALUES('waiting','g','m','agent',0,'queued',1);"
        ).unwrap();
        assert!(db::set_group_archived(&conn, "g", true).is_err());
        let fingerprint = {
            let tx = conn.transaction().unwrap();
            inspect(&tx, None, "g", true).unwrap().fingerprint.unwrap()
        };
        let expired = sign(fingerprint, 1).unwrap();
        assert!(matches!(
            apply(&conn, None, "g", true, Some(&expired)),
            Err(Error::Changed)
        ));
        let plan = preview(&mut conn, None, "g", true).unwrap();
        assert_eq!(plan.queued, 1);
        let applied = apply(&conn, None, "g", true, plan.confirmation.as_deref()).unwrap();
        assert!(applied.group.archived);
        assert!(!db::set_group_archived(&conn, "g", false).unwrap().archived);
        assert!(db::retry_run(&conn, "waiting").is_err());
        assert_eq!(db::get_runs(&conn, "g").unwrap().len(), 1);
    }
}
