//! Personal Web profiles overlay active memberships. They never rename a login
//! or mutate the historical Member records used by the desktop and scheduler.
use super::{session::session_error, web_emit, AppState};
use crate::{accounts::avatar, auth::WebSession, db};
use axum::{
    extract::{Path, RawQuery, State},
    http::StatusCode,
    Extension, Json,
};
use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

type Error = (StatusCode, &'static str);
type Outcome<T> = Result<T, Error>;
const INVALID: Error = (StatusCode::BAD_REQUEST, "个人资料格式有误。");
const STORAGE: Error = (StatusCode::INTERNAL_SERVER_ERROR, "个人资料操作失败。");
const PREFIX: &str = "web_account_profile:";

#[derive(Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    nickname: String,
    avatar: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct MemberProfile {
    member_id: String,
    #[serde(flatten)]
    profile: Profile,
}

fn validate(value: serde_json::Value) -> Outcome<Profile> {
    // A PUT replaces both fields. Only an explicit null clears the avatar.
    if value.get("avatar").is_none() {
        return Err(INVALID);
    }
    let mut profile: Profile = serde_json::from_value(value).map_err(|_| INVALID)?;
    if profile.nickname.chars().any(char::is_control) {
        return Err(INVALID);
    }
    profile.nickname = profile.nickname.trim().to_owned();
    if profile.nickname.chars().count() > 32 {
        return Err(INVALID);
    }
    if let Some(image) = &profile.avatar {
        profile.avatar = Some(avatar::normalize(image).ok_or(INVALID)?);
    }
    Ok(profile)
}

fn check(conn: &Connection, session: &WebSession, query: Option<String>) -> Outcome<()> {
    if query.is_some_and(|q| !q.is_empty()) {
        return Err(INVALID);
    }
    session
        .check(conn)
        .map_err(|e| (session_error(e), "无法验证当前会话。"))
}

pub(super) async fn get(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    RawQuery(query): RawQuery,
) -> Outcome<Json<Profile>> {
    let mut conn = db::open_db(&state.db_path).map_err(|_| STORAGE)?;
    let tx = conn.transaction().map_err(|_| STORAGE)?;
    check(&tx, &session, query)?;
    let value = db::get_setting_str(&tx, &format!("{PREFIX}{}", session.claims.sub))
        .map_err(|_| STORAGE)?;
    let profile = value
        .map(|s| serde_json::from_str(&s))
        .transpose()
        .map_err(|_| STORAGE)?
        .unwrap_or_default();
    Ok(Json(profile))
}

pub(super) fn clear(conn: &Connection, target: &str) -> Outcome<()> {
    let key = format!("{PREFIX}{target}");
    conn.execute("DELETE FROM app_settings WHERE key=?1", [&key])
        .map_err(|_| STORAGE)?;
    if db::get_setting_str(conn, &key)
        .map_err(|_| STORAGE)?
        .is_some()
    {
        return Err(STORAGE);
    }
    Ok(())
}

pub(super) async fn update(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    RawQuery(query): RawQuery,
    Json(value): Json<serde_json::Value>,
) -> Outcome<Json<Profile>> {
    let profile = validate(value)?;
    let mut conn = db::open_db(&state.db_path).map_err(|_| STORAGE)?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| STORAGE)?;
    check(&tx, &session, query)?;
    let user = &session.claims.sub;
    if profile == Profile::default() {
        clear(&tx, user)?;
    } else {
        let key = format!("{PREFIX}{user}");
        let value = serde_json::to_string(&profile).map_err(|_| STORAGE)?;
        db::set_setting_str(&tx, &key, &value).map_err(|_| STORAGE)?;
        if db::get_setting_str(&tx, &key)
            .map_err(|_| STORAGE)?
            .as_ref()
            != Some(&value)
        {
            return Err(STORAGE);
        }
    }
    let groups = tx
        .prepare(
            "SELECT DISTINCT group_id FROM members WHERE auth_user_id=?1
             AND kind='user' AND is_active=1 AND COALESCE(roster_hidden,0)=0",
        )
        .map_err(|_| STORAGE)?
        .query_map([user], |r| r.get::<_, String>(0))
        .map_err(|_| STORAGE)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| STORAGE)?;
    tx.commit().map_err(|_| STORAGE)?;
    for group in groups {
        web_emit(&state.tx, &group, "member_updated", None, None, None, None);
    }
    Ok(Json(profile))
}

pub(super) async fn group(
    State(state): State<Arc<AppState>>,
    Extension(session): Extension<Arc<WebSession>>,
    Path(group_id): Path<String>,
    RawQuery(query): RawQuery,
) -> Outcome<Json<Vec<MemberProfile>>> {
    let mut conn = db::open_db(&state.db_path).map_err(|_| STORAGE)?;
    let tx = conn.transaction().map_err(|_| STORAGE)?;
    check(&tx, &session, query)?;
    if !db::user_can_access_group(&tx, &session.claims.sub, &group_id).map_err(|_| STORAGE)? {
        return Err((StatusCode::FORBIDDEN, "无权访问该群组。"));
    }
    db::get_group(&tx, &group_id).map_err(|_| (StatusCode::NOT_FOUND, "找不到群聊。"))?;
    let mut query = tx
        .prepare(
            "SELECT m.id, p.value FROM members m
             JOIN users u ON u.id=m.auth_user_id
             JOIN app_settings p ON p.key=?1||u.id
             WHERE m.group_id=?2 AND m.kind='user' AND m.is_active=1 AND COALESCE(m.roster_hidden,0)=0
             AND NOT EXISTS (SELECT 1 FROM app_settings
                         WHERE key='web_account_status:'||u.id AND value IN ('disabled','deleted'))
             ORDER BY m.created_at,m.id",
        )
        .map_err(|_| STORAGE)?;
    let mut rows = query.query([PREFIX, &group_id]).map_err(|_| STORAGE)?;
    let mut profiles = Vec::new();
    while let Some(row) = rows.next().map_err(|_| STORAGE)? {
        let value: String = row.get(1).map_err(|_| STORAGE)?;
        let profile = serde_json::from_str(&value).map_err(|_| STORAGE)?;
        if profile != Profile::default() {
            profiles.push(MemberProfile {
                member_id: row.get(0).map_err(|_| STORAGE)?,
                profile,
            });
        }
    }
    Ok(Json(profiles))
}
