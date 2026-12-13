//! Group display data is independent of the workspace and member identities.
use super::{guide, guide_access};
use crate::{
    accounts::{avatar, desktop},
    auth,
    db::{self, AppResult},
};
use rusqlite::{named_params, params, Connection, Transaction};
use serde::{Deserialize, Serialize};

const AVATAR_PREFIX: &str = "group_avatar:";

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub group_id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub can_edit: bool,
    pub can_manage: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    pub name: String,
    // A full replacement requires an explicit null to clear an avatar.
    pub avatar: serde_json::Value,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Error {
    Invalid,
    Denied,
    Storage,
}

impl Error {
    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::Invalid => "请填写 1 至 64 个字符的群名，并使用有效的群头像。",
            Self::Denied => "无权修改该群的资料。",
            Self::Storage => "无法保存群资料。",
        }
    }
}

// None denotes the local desktop administrator. Web callers always provide
// the account from their verified session, including platform administrators.
pub(crate) fn list(conn: &Connection, user: Option<&str>) -> AppResult<Vec<Profile>> {
    select(conn, user, None)
}

pub(crate) fn can_manage(conn: &Connection, user: Option<&str>, id: &str) -> AppResult<bool> {
    Ok(select(conn, user, Some(id))?
        .pop()
        .is_some_and(|group| group.can_manage))
}

fn select(conn: &Connection, user: Option<&str>, target: Option<&str>) -> AppResult<Vec<Profile>> {
    let admin = match user {
        Some(user) if auth::account_blocked(conn, user)? => return Ok(Vec::new()),
        Some(user) => db::is_admin_user(conn, user)?,
        None => {
            if !matches!(desktop::startup(conn)?, desktop::Startup::Ready { .. }) {
                return Ok(Vec::new());
            }
            true
        }
    };
    let access = guide::access(conn)?;
    if access == Some(guide::Access::Empty) && admin {
        return Ok(Vec::new());
    }
    let pending = matches!(
        db::get_setting_str(conn, "desktop_setup_step")?.as_deref(),
        Some("admin" | "environment")
    );
    let mut stmt = conn
        .prepare(
            "WITH seats AS (
                SELECT id,group_id FROM members WHERE auth_user_id=:viewer AND kind='user'
                   AND is_active=1 AND COALESCE(roster_hidden,0)=0
             )
             SELECT g.id,g.name,s.value,
                    COALESCE(g.archived,0)=0, COALESCE(g.is_system,0)=0
                    AND (g.id<>:guide OR NOT :locked)
                    AND (:admin OR EXISTS(SELECT 1 FROM seats WHERE group_id=g.id AND id=g.owner_member_id))
             FROM groups g LEFT JOIN app_settings s ON s.key=:prefix||g.id
             WHERE (:admin OR g.id IN (SELECT group_id FROM seats))
               AND (g.id<>:guide OR NOT :hidden)
               AND (:target IS NULL OR g.id=:target)
             ORDER BY g.archived,g.created_at DESC,g.id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(
            named_params! {
                ":viewer": user,
                ":guide": guide::GROUP,
                ":locked": access.is_some(),
                ":admin": admin,
                ":prefix": AVATAR_PREFIX,
                ":hidden": pending || access == Some(guide::Access::Empty),
                ":target": target,
            },
            |row| {
                let can_manage: bool = row.get(4)?;
                Ok(Profile {
                    group_id: row.get(0)?,
                    name: row.get(1)?,
                    avatar: row.get(2)?,
                    can_edit: can_manage && row.get::<_, bool>(3)?,
                    can_manage,
                })
            },
        )
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

pub(crate) fn update(
    tx: &Transaction<'_>,
    user: Option<&str>,
    id: &str,
    change: Change,
) -> Result<Profile, Error> {
    guide_access::require_mutable(tx, id).map_err(|_| Error::Denied)?;
    let current = || {
        select(tx, user, Some(id))
            .map_err(|_| Error::Storage)?
            .pop()
            .ok_or(Error::Denied)
    };
    if !current()?.can_edit {
        return Err(Error::Denied);
    }
    let name = change.name.trim();
    if change.name.chars().any(char::is_control) || !(1..=64).contains(&name.chars().count()) {
        return Err(Error::Invalid);
    }
    let avatar = match change.avatar {
        serde_json::Value::Null => None,
        serde_json::Value::String(value) => Some(avatar::normalize(&value).ok_or(Error::Invalid)?),
        _ => return Err(Error::Invalid),
    };
    if tx
        .execute("UPDATE groups SET name=?1 WHERE id=?2", params![name, id])
        .map_err(|_| Error::Storage)?
        != 1
    {
        return Err(Error::Storage);
    }
    let key = format!("{AVATAR_PREFIX}{id}");
    match &avatar {
        Some(value) => {
            let changed = tx
                .execute(
                    "INSERT INTO app_settings(key,value) VALUES(?1,?2)
                     ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![key, value],
                )
                .map_err(|_| Error::Storage)?;
            if changed != 1 {
                return Err(Error::Storage);
            }
        }
        None => {
            tx.execute("DELETE FROM app_settings WHERE key=?1", [key])
                .map_err(|_| Error::Storage)?;
        }
    }
    let saved = current()?;
    if saved.name != name || saved.avatar != avatar || !saved.can_edit {
        return Err(Error::Storage);
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_group_profiles_wait_for_setup_and_protect_the_guide() {
        let file = tempfile::NamedTempFile::new().unwrap();
        db::init_db(file.path()).unwrap();
        let mut conn = db::open_db(file.path()).unwrap();
        conn.execute_batch(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at,group_kind)
                VALUES('chat','before','.','other-owner',5,'chat');
             INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at)
                VALUES('other-owner','chat','user','Other','','',1);"
        ).unwrap();
        let save = |conn: &mut Connection, id: &str| -> Result<Profile, Error> {
            let tx = conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .unwrap();
            let result = update(
                &tx,
                None,
                id,
                Change {
                    name: "  local  ".into(),
                    avatar: serde_json::Value::Null,
                },
            )?;
            tx.commit().unwrap();
            Ok(result)
        };
        db::set_setting_str(&conn, "desktop_setup_step", "admin").unwrap();
        assert!(list(&conn, None).unwrap().is_empty());
        assert_eq!(save(&mut conn, "chat").unwrap_err(), Error::Denied);
        db::set_setting_str(&conn, "desktop_setup_step", "ready").unwrap();
        db::set_setting_str(&conn, "desktop_guide_access", "empty").unwrap();
        assert!(list(&conn, None).unwrap().is_empty());
        db::set_setting_str(&conn, "desktop_guide_access", "chat").unwrap();
        let saved = save(&mut conn, "chat").unwrap();
        assert_eq!(saved.name, "local");
        assert!(saved.can_edit);
        assert!(list(&conn, None).unwrap().contains(&saved));
        conn.execute("UPDATE groups SET is_system=0 WHERE id=?1", [guide::GROUP])
            .unwrap();
        assert!(list(&conn, None)
            .unwrap()
            .iter()
            .any(|p| p.group_id == guide::GROUP && !p.can_edit));
        assert_eq!(save(&mut conn, guide::GROUP).unwrap_err(), Error::Denied);
        conn.execute("UPDATE groups SET archived=1 WHERE id='chat'", [])
            .unwrap();
        assert_eq!(save(&mut conn, "chat").unwrap_err(), Error::Denied);
    }
}
