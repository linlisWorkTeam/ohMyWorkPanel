//! An invitation grants exactly one ordinary membership. Public previews are
//! informational only. Every write rechecks the slot under the SQLite writer lock.
use super::{auth, web_setup};
use crate::db::{self, AppResult};
use crate::groups::guide_access;
use crate::models::Member;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

#[cfg(test)]
mod tests;

/// Positive deadlines belong to older links and must never be reset on upgrade.
const NO_EXPIRY: i64 = 0;
const REVOKED: i64 = -1;

#[derive(Clone)]
pub struct GroupInvite {
    pub token: String,
    pub group_id: String,
    pub member_id: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitePreview {
    pub group_name: String,
    pub display_name: String,
    pub expires_at: i64,
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

pub fn create_group_invite(
    c: &Connection,
    group_id: &str,
    member_id: &str,
    created_by_user_id: Option<&str>,
) -> AppResult<GroupInvite> {
    guide_access::require_mutable(c, group_id)?;
    let token = db::id();
    // None is the existing local desktop path. Web always supplies the actor.
    let issued = c.execute(
        "INSERT INTO group_invites(token,group_id,member_id,created_by_user_id,expires_at,created_at)
         SELECT ?1,g.id,m.id,?4,?5,?6 FROM groups g JOIN members m ON m.group_id=g.id
         WHERE g.id=?2 AND COALESCE(g.archived,0)=0 AND m.id=?3 AND m.kind='user' AND m.auth_user_id IS NULL
           AND m.is_active=1 AND COALESCE(m.roster_hidden,0)=0 AND m.id<>g.owner_member_id
           AND (?4 IS NULL OR EXISTS(SELECT 1 FROM users WHERE id=?4 AND is_admin=1
             AND NOT EXISTS(SELECT 1 FROM app_settings
               WHERE key='web_account_status:'||?4 AND value IN ('disabled','deleted'))))",
        params![token, group_id, member_id, created_by_user_id, NO_EXPIRY, db::now()],
    ).map_err(|_| "无法签发邀请。".to_string())?;
    if issued != 1 {
        return Err("邀请成员不可用或无权签发邀请。".into());
    }
    Ok(GroupInvite {
        token,
        group_id: group_id.into(),
        member_id: member_id.into(),
        expires_at: NO_EXPIRY,
    })
}

struct Grant {
    group_id: String,
    member_id: String,
    preview: InvitePreview,
}

fn lookup(c: &Connection, token: &str) -> AppResult<Grant> {
    let row = c.query_row(
        "SELECT i.group_id,i.member_id,i.expires_at,i.consumed_at IS NOT NULL OR m.auth_user_id IS NOT NULL,
                g.name,m.display_name,m.is_active=1 AND COALESCE(m.roster_hidden,0)=0,COALESCE(g.archived,0)<>0
         FROM group_invites i JOIN groups g ON g.id=i.group_id
         JOIN members m ON m.id=i.member_id AND m.group_id=i.group_id
         WHERE i.token=?1 AND m.kind='user' AND m.id<>g.owner_member_id",
        [token],
        |r| Ok((
            r.get::<_,String>(0)?, r.get::<_,String>(1)?, r.get::<_,i64>(2)?,
            r.get::<_,bool>(3)?, r.get::<_,String>(4)?, r.get::<_,String>(5)?, r.get::<_,bool>(6)?, r.get::<_,bool>(7)?
        )),
    ).optional().map_err(|_| "无法核对邀请。".to_string())?;
    let reason = match row {
        None => "邀请不存在或已失效",
        Some((_, _, _, true, ..)) => "邀请已被使用",
        Some((_, _, REVOKED, ..)) => "邀请已撤销",
        Some((_, _, deadline, ..)) if deadline != NO_EXPIRY && deadline <= db::now() => {
            "邀请已过期"
        }
        Some((_, _, _, _, _, _, false, _)) => "邀请成员已移除",
        Some((ref group, ..)) if guide_access::require_mutable(c, group).is_err() => {
            "邀请不存在或已失效"
        }
        Some((_, _, _, _, _, _, _, true)) => "群已归档，请先恢复群。",
        Some((group_id, member_id, expires_at, _, group_name, display_name, _, false)) => {
            return Ok(Grant {
                group_id,
                member_id,
                preview: InvitePreview {
                    group_name,
                    display_name,
                    expires_at,
                    valid: true,
                    reason: None,
                },
            });
        }
    };
    // A spent or invalid bearer must not reveal current group or member names.
    Ok(Grant {
        group_id: String::new(),
        member_id: String::new(),
        preview: InvitePreview {
            group_name: String::new(),
            display_name: String::new(),
            expires_at: 0,
            valid: false,
            reason: Some(reason.into()),
        },
    })
}

pub fn preview_invite(c: &Connection, token: &str) -> AppResult<InvitePreview> {
    Ok(lookup(c, token)?.preview)
}

fn bind(tx: &Transaction<'_>, token: &str, grant: &Grant, user_id: &str) -> AppResult<Member> {
    let member = db::resolve_user_member_auth_id(tx, &grant.group_id, Some(user_id), None, None)?;
    let bound = tx
        .execute(
            "UPDATE members SET auth_user_id=?1 WHERE id=?2 AND group_id=?3 AND kind='user'
         AND auth_user_id IS NULL AND is_active=1 AND COALESCE(roster_hidden,0)=0",
            params![member, grant.member_id, grant.group_id],
        )
        .map_err(|_| "无法绑定成员。".to_string())?;
    if bound != 1 {
        return Err("邀请已被使用或成员不可用".into());
    }
    let consumed = tx.execute(
        "UPDATE group_invites SET consumed_at=?1 WHERE token=?2 AND group_id=?3 AND member_id=?4
           AND consumed_at IS NULL AND (expires_at=0 OR expires_at>?1)",
        params![db::now(),token,grant.group_id,grant.member_id],
    ).map_err(|_| "无法确认邀请。".to_string())?;
    if consumed != 1 {
        return Err("邀请已失效".into());
    }
    db::get_member(tx, &grant.member_id)
}

pub fn accept_invite(c: &Connection, token: &str, user_id: &str) -> AppResult<Member> {
    let tx =
        Transaction::new_unchecked(c, TransactionBehavior::Immediate).map_err(|e| e.to_string())?;
    let grant = lookup(&tx, token)?;
    if let Some(reason) = grant.preview.reason {
        return Err(reason);
    }
    let member = bind(&tx, token, &grant, user_id)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(member)
}

#[derive(Debug, PartialEq)]
pub(crate) enum Failure {
    Forbidden,
    Conflict,
    Storage,
}

pub(crate) struct Registration {
    pub user_id: String,
    pub jwt: String,
    pub group_id: String,
}

pub(crate) fn register(
    c: &Connection,
    code: &str,
    username: &str,
    password: &str,
) -> Result<Registration, Failure> {
    // Do not hash arbitrary anonymous requests or hold the writer lock during Argon2.
    registration_grant(c, code)?;
    let hash = auth::hash_password(password).map_err(|_| Failure::Storage)?;
    register_hashed(c, code, username, &hash, auth::create_jwt)
}

fn registration_grant(c: &Connection, code: &str) -> Result<Grant, Failure> {
    if code.is_empty() || web_setup::required(c).map_err(|_| Failure::Storage)? {
        return Err(Failure::Forbidden);
    }
    let grant = lookup(c, code).map_err(|_| Failure::Storage)?;
    if !grant.preview.valid {
        return Err(Failure::Forbidden);
    }
    Ok(grant)
}

fn register_hashed(
    c: &Connection,
    code: &str,
    username: &str,
    hash: &str,
    sign: impl FnOnce(&str, &str) -> AppResult<String>,
) -> Result<Registration, Failure> {
    let tx = Transaction::new_unchecked(c, TransactionBehavior::Immediate)
        .map_err(|_| Failure::Storage)?;
    let grant = registration_grant(&tx, code)?;
    let username = username.trim();
    if username.eq_ignore_ascii_case("root") {
        return Err(Failure::Conflict);
    }
    let user_id = db::id();
    let inserted = tx
        .execute(
            "INSERT INTO users(id,username,password_hash,created_at,is_admin)
         VALUES(?1,?2,?3,?4,0) ON CONFLICT(username) DO NOTHING",
            params![user_id, username, hash, db::now()],
        )
        .map_err(|_| Failure::Storage)?;
    if inserted != 1 {
        return Err(Failure::Conflict);
    }
    bind(&tx, code, &grant, &user_id).map_err(|_| Failure::Forbidden)?;
    // If signing fails, the account and token are both still available to retry.
    let jwt = sign(&user_id, username).map_err(|_| Failure::Storage)?;
    auth::store_session(&tx, &user_id, &jwt).map_err(|_| Failure::Storage)?;
    tx.commit().map_err(|_| Failure::Storage)?;
    Ok(Registration {
        user_id,
        jwt,
        group_id: grant.group_id,
    })
}

pub(crate) fn revoke(
    c: &Connection,
    actor: &str,
    group: &str,
    member: &str,
) -> Result<(), Failure> {
    let tx = Transaction::new_unchecked(c, TransactionBehavior::Immediate)
        .map_err(|_| Failure::Storage)?;
    db::require_admin(&tx, actor).map_err(|_| Failure::Forbidden)?;
    guide_access::require_mutable(&tx, group).map_err(|_| Failure::Forbidden)?;
    let revoked = tx.execute(
        "UPDATE group_invites SET expires_at=?1
         WHERE group_id=?2 AND member_id=?3 AND consumed_at IS NULL AND (expires_at=0 OR expires_at>?4)",
        params![REVOKED,group,member,db::now()],
    ).map_err(|_| Failure::Storage)?;
    if revoked == 0 {
        return Err(Failure::Conflict);
    }
    let hidden = tx
        .execute(
            "UPDATE members SET is_active=0,roster_hidden=1
         WHERE id=?1 AND group_id=?2 AND kind='user' AND auth_user_id IS NULL AND is_active=1
           AND COALESCE(roster_hidden,0)=0
           AND EXISTS(SELECT 1 FROM groups g WHERE g.id=?2 AND g.owner_member_id<>?1)",
            params![member, group],
        )
        .map_err(|_| Failure::Storage)?;
    if hidden != 1 {
        return Err(Failure::Conflict);
    }
    tx.commit().map_err(|_| Failure::Storage)
}
