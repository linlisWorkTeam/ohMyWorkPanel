//! Interactive settings are editable only by the human creator. In particular,
//! platform administration and approval permissions do not grant rule edits.
use super::{
    guide_access,
    rules::{self, RuleConfig},
};
use crate::db::{self, AppResult};
use rusqlite::{Connection, TransactionBehavior};
use std::path::Path;

#[derive(serde::Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuleView {
    #[serde(flatten)]
    pub config: RuleConfig,
    pub can_edit: bool,
    pub notice: Option<String>,
}

pub(crate) fn view(conn: &Connection, group: &str, user: Option<&str>) -> AppResult<RuleView> {
    guide_access::require_visible(conn, group)?;
    let config = rules::read(conn, group)?;
    let can_edit = !db::group_archived(conn, group)?
        && guide_access::require_mutable(conn, group).is_ok()
        && rules::creator(conn, group, user)?;
    let notice =
        db::get_setting_str(conn, &format!("rule_files.notice.{group}"))?.filter(|s| !s.is_empty());
    Ok(RuleView {
        config,
        can_edit,
        notice,
    })
}

pub(crate) enum Change {
    Full(RuleConfig),
    Text(String),
}

// Re-read legacy text updates under the write lock so an old client cannot
// accidentally clear structured rules created by another browser.
pub(crate) fn write(
    conn: &mut Connection,
    group: &str,
    user: Option<&str>,
    change: Change,
) -> AppResult<RuleView> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let config = match change {
        Change::Full(config) if config.group_id == group => config,
        Change::Full(_) => return Err("规则所属群不匹配。".into()),
        Change::Text(text) => RuleConfig {
            announcement: text,
            ..rules::read(&tx, group)?
        },
    };
    rules::save(&tx, user, &config)?;
    let result = view(&tx, group, user)?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(result)
}

pub(crate) fn groups(path: &Path) -> AppResult<Vec<String>> {
    let conn = db::open_db(path)?;
    let mut stmt=conn.prepare(
        "SELECT id FROM groups WHERE archived=0 AND is_system=0 AND group_kind='project' AND workspace_path<>''"
    ).map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map([], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

// The file check runs outside the SQLite write transaction. Keep the last
// migration notice available to the owner after the original file is retired.
fn notify(path: &Path, group: &str, result: AppResult<Option<String>>) -> AppResult<()> {
    let message = match result {
        Ok(None) => return Ok(()),
        Ok(Some(text)) => text,
        Err(_) => "未能核对工作区的旧公告文件，请在该工作区检查是否仍有通用规则。".to_string(),
    };
    let conn = db::open_db(path)?;
    db::edit_group_config(&conn, || {
        if db::group_archived(&conn, group)? {
            return Ok(());
        }
        db::set_setting_str(&conn, &format!("rule_files.notice.{group}"), &message)
    })
}

pub(crate) async fn web_check(path: &Path, group: &str) -> AppResult<()> {
    notify(path, group, super::rule_files::web(path, group).await)
}

#[cfg(test)]
#[test]
fn archive_settings_discard_late_background_migration_notice() {
    let file = tempfile::NamedTempFile::new().unwrap();
    db::init_db(file.path()).unwrap();
    let conn = db::open_db(file.path()).unwrap();
    conn.execute("INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES('g','G','shared','u',1)",[]).unwrap();
    notify(file.path(), "g", Ok(Some("before".into()))).unwrap();
    conn.execute("UPDATE groups SET archived=1 WHERE id='g'", [])
        .unwrap();
    for outcome in [Ok(Some("late".into())), Err("late".into())] {
        notify(file.path(), "g", outcome).unwrap();
        assert_eq!(
            db::get_setting_str(&conn, "rule_files.notice.g")
                .unwrap()
                .as_deref(),
            Some("before")
        );
    }
}

#[cfg(feature = "gui")]
pub(crate) fn desktop_check(path: &Path, group: &str) -> AppResult<()> {
    notify(path, group, super::rule_files::desktop(path, group))
}
