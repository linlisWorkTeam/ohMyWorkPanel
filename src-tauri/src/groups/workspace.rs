//! Rebase member working directories under the group write transaction.
//! A switch writes only SQLite. Provisioning the directory is an execution
//! concern, and must never copy the previous workspace or its contents.
use crate::{
    db::{self, AppResult},
    memory,
    models::Group,
};
use rusqlite::{params, Connection};
use std::{
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

#[cfg(test)]
mod tests;

const INVALID: &str = "成员工作目录必须位于项目内，不能包含上级路径、文件或链接。";

fn existing(path: &Path) -> AppResult<Option<fs::Metadata>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(INVALID.into()),
    };
    if meta.is_symlink() {
        return Err(INVALID.into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0 {
            return Err(INVALID.into());
        }
    }
    Ok(Some(meta))
}

fn plain_directory(path: &Path, allow_missing: bool) -> AppResult<()> {
    let mut current = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => return Err(INVALID.into()),
            Component::CurDir => continue,
            Component::Prefix(_) | Component::RootDir => {
                current.push(part.as_os_str());
                continue;
            }
            Component::Normal(name) => current.push(name),
        }
        // Inspect every component, including dangling links and Windows
        // junctions. canonicalize() alone would silently traverse them.
        match existing(&current)? {
            Some(meta) if meta.is_dir() => {}
            None if allow_missing => break,
            _ => return Err(INVALID.into()),
        }
    }
    Ok(())
}

// Windows stores both ordinary user-selected paths and canonical member
// paths. Compare components in the same representation even if the old root
// was moved and can no longer be canonicalized.
fn comparable(path: &Path) -> PathBuf {
    #[cfg(windows)]
    if let Some(raw) = path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        if let Some(share) = raw.strip_prefix(r"UNC\") {
            return PathBuf::from(format!(r"\\{share}"));
        }
        if raw.as_bytes().get(1) == Some(&b':') {
            return PathBuf::from(raw);
        }
    }
    path.to_path_buf()
}

fn relative_only(path: &Path) -> AppResult<()> {
    for component in path.components() {
        match component {
            Component::CurDir => continue,
            Component::Normal(name) => {
                let part = name.to_str().ok_or(INVALID)?;
                if part.contains('\0') {
                    return Err(INVALID.into());
                }
                #[cfg(windows)]
                if part.contains(':') || part.ends_with([' ', '.']) {
                    return Err(INVALID.into());
                }
            }
            _ => return Err(INVALID.into()),
        }
    }
    Ok(())
}

fn rebase(
    former: &Group,
    target: &Path,
    member: &str,
    stored: Option<&str>,
) -> AppResult<Option<String>> {
    // Desktop also opens the private layout for agents with a custom cwd.
    let private = memory::default_agent_workspace(Path::new(""), member);
    relative_only(&private)?;
    let directory = target.join(private);
    plain_directory(&directory.join("scratch"), true)?;
    if existing(&directory.join("memory.md"))?.is_some_and(|m| !m.is_file()) {
        return Err(INVALID.into());
    }
    let Some(configured) = stored.map(str::trim).filter(|v| !v.is_empty()) else {
        // Empty means the group root for Runner and a private subdirectory
        // for desktop. Do not turn either default into an explicit override.
        return Ok(stored.map(str::to_owned));
    };
    let old = Path::new(&former.workspace_path);
    let path = comparable(Path::new(configured));
    let relative = if path.is_absolute() {
        let root = comparable(old);
        let under = if old.is_absolute() {
            path.strip_prefix(&root).ok().or_else(|| {
                path.strip_prefix(comparable(&old.canonicalize().ok()?))
                    .ok()
            })
        } else {
            None
        };
        match under {
            Some(relative) => relative,
            None if former.is_system => return Ok(Some(configured.to_owned())),
            None => return Err(INVALID.into()),
        }
    } else {
        path.as_path()
    };
    relative_only(relative)?;
    if old.is_absolute() {
        plain_directory(&old.join(relative), true)?;
    }
    // PathBuf::join("") would store an extra separator for a root
    // override. Keep the canonical spelling stable after reopen.
    let mut new = target.to_path_buf();
    for component in relative.components() {
        if let Component::Normal(name) = component {
            new.push(name);
        }
    }
    plain_directory(&new, true)?;
    Ok(Some(new.to_str().ok_or(INVALID)?.to_owned()))
}

pub(crate) fn prepare(c: &Connection, former: &Group, target: &Path) -> AppResult<()> {
    if !target.is_absolute() || target.parent().is_none() {
        return Err(INVALID.into());
    }
    plain_directory(target, false)?;
    let root = target.canonicalize().map_err(|_| INVALID)?;
    let shared = root.join(".ohmyworkpanel").join("memory");
    plain_directory(&shared, true)?;
    if existing(&shared.join("group.md"))?.is_some_and(|m| !m.is_file()) {
        return Err(INVALID.into());
    }
    let profiles = c
        .prepare(
            "SELECT m.id,m.kind,p.workspace_path FROM members m
         JOIN agent_profiles p ON p.member_id=m.id WHERE m.group_id=?1 ORDER BY m.id",
        )
        .and_then(|mut q| {
            q.query_map([&former.id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|e| e.to_string())?;
    let ts = db::now();
    for (member, kind, path) in profiles {
        let workspace = if kind == "agent" {
            rebase(former, &root, &member, path.as_deref())?
        } else {
            path
        };
        let n = c
            .execute(
                "UPDATE agent_profiles SET workspace_path=?1,cli_session_id=NULL,
             warm_status='cold',last_heartbeat_at=NULL,updated_at=?2
            WHERE member_id=?3 AND EXISTS(SELECT 1 FROM members WHERE id=?3 AND group_id=?4)",
                params![workspace, ts, member, former.id],
            )
            .map_err(|e| e.to_string())?;
        let persisted:bool=c.query_row(
            "SELECT EXISTS(SELECT 1 FROM agent_profiles WHERE member_id=?1 AND workspace_path IS ?2
               AND cli_session_id IS NULL AND warm_status='cold' AND last_heartbeat_at IS NULL)",
            params![member,workspace],|row|row.get(0),
        ).map_err(|e|e.to_string())?;
        if n != 1 || !persisted {
            return Err("成员工作目录更新失败。".into());
        }
    }
    Ok(())
}
