//! A confirmation must match the preview shown to this account, for this version
//! and workspace. Never hold a SQLite write lock while waiting for Git.
use super::access::{require_manager, Error, Target, Versions};
use super::git_binding::{self, Binding};
use super::{versions, ProjectVersion};
use crate::db::{self, AppResult};
use crate::models::Group;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub preview_id: String,
    #[serde(flatten)]
    pub binding: Binding,
}

const CHANGED: &str = "Git 引用、工作区或预览已变更，请重新预览。";

fn prefix(version: &str) -> String {
    format!("version.git.preview.{}.{version}.", version.len())
}

pub(super) fn discard(conn: &Connection, version: &str) -> AppResult<()> {
    conn.execute(
        "DELETE FROM app_settings WHERE instr(key,?1)=1",
        [prefix(version)],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

impl Versions<'_> {
    fn preview_key(&self, version: &str) -> String {
        format!(
            "{}{}",
            prefix(version),
            self.user.unwrap_or("seed-user-root")
        )
    }

    fn git_target(&self, version: &str) -> Result<Group, Error> {
        let conn = db::open_db(self.path).map_err(Error::Storage)?;
        let row = super::get_version(&conn, version).map_err(Error::NotFound)?;
        let group = self.group(&row.group_id)?;
        require_manager(&conn, &group, self.user, None).map_err(Error::Denied)?;
        versions::require_current(&conn, version).map_err(Error::Invalid)?;
        Ok(group)
    }

    fn verify_preview(
        &self,
        conn: &Connection,
        version: &str,
        group: &Group,
        preview: &Preview,
    ) -> AppResult<()> {
        let expected = serde_json::to_string(&(&group.id, &group.workspace_path, preview))
            .map_err(|e| e.to_string())?;
        if db::get_setting_str(conn, &self.preview_key(version))?.as_deref()
            != Some(expected.as_str())
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    pub async fn preview_git(
        &self,
        version: &str,
        kind: &str,
        value: &str,
    ) -> Result<Preview, Error> {
        let group = self.git_target(version)?;
        let binding = git_binding::resolve(&group, self.path, self.user.is_some(), kind, value)
            .await
            .map_err(Error::Invalid)?;
        let preview = Preview {
            preview_id: db::id(),
            binding,
        };
        self.change(Target::Version(version), None, |_, conn, current| {
            versions::require_current(conn, version)?;
            if current.id != group.id || current.workspace_path != group.workspace_path {
                return Err(CHANGED.into());
            }
            let stored = serde_json::to_string(&(&group.id, &group.workspace_path, &preview))
                .map_err(|e| e.to_string())?;
            db::set_setting_str(conn, &self.preview_key(version), &stored)?;
            Ok(preview)
        })
    }

    pub async fn set_git(
        &self,
        version: &str,
        preview: Option<Preview>,
    ) -> Result<ProjectVersion, Error> {
        if let Some(p) = &preview {
            let group = self.git_target(version)?;
            self.verify_preview(
                &db::open_db(self.path).map_err(Error::Storage)?,
                version,
                &group,
                p,
            )
            .map_err(Error::Invalid)?;
            let resolved = git_binding::resolve(
                &group,
                self.path,
                self.user.is_some(),
                &p.binding.kind,
                &p.binding.value,
            )
            .await
            .map_err(Error::Invalid)?;
            if p.binding != resolved {
                return Err(Error::Invalid(CHANGED.into()));
            }
        }
        self.change(Target::Version(version), None, |_, conn, current| {
            versions::require_current(conn, version)?;
            if let Some(p) = &preview {
                self.verify_preview(conn, version, current, p)?;
            }
            super::git_release::ensure_clear(conn, version)?;
            super::git_release::discard(conn, version)?;
            git_binding::save(conn, version, preview.as_ref().map(|p| &p.binding))?;
            discard(conn, version)?;
            super::get_version(conn, version)
        })
    }
}
