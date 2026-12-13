//! Private, local-only recovery image. Preserve committed WAL pages and row ids.
use crate::db::AppResult;
use rusqlite::Connection;
use std::{
    fs,
    path::{Path, PathBuf},
};
const DATABASE: &str = "panel.sqlite3";
const KEY: &str = "panel.key";
const PROGRAM: &str = "desktop.bak";
#[cfg(test)]
mod tests;
use crate::operations::release_drain;
use rusqlite::{DatabaseName, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Write};

pub(super) mod recover;
fn snapshot(db: &Path, target: &Path) -> AppResult<()> {
    let source =
        Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| INVALID)?;
    source
        .backup(DatabaseName::Main, target, None)
        .map_err(|_| INVALID)?;
    Connection::open(target)
        .and_then(|c| c.execute_batch("PRAGMA journal_mode=DELETE;"))
        .map_err(|_| INVALID)?;
    Ok(())
}

const MANIFEST: &str = "checkpoint.json";
const INVALID: &str = "无法验证更新前备份，安装已停止。";

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Inventory {
    version: u8,
    database: String,
    key: Option<String>,
    program: String,
}

fn regular(path: &Path) -> AppResult<fs::Metadata> {
    fs::symlink_metadata(path)
        .ok()
        .filter(|meta| meta.is_file() && meta.len() > 0)
        .ok_or_else(|| INVALID.to_string())
}

pub(super) fn hash(path: &Path) -> AppResult<String> {
    let info = regular(path)?;
    let mut source = fs::File::open(path).map_err(|_| INVALID)?;
    let mut digest = Sha256::new();
    if io::copy(&mut source, &mut digest).map_err(|_| INVALID)? != info.len() {
        return Err(INVALID.into());
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn key_present(path: &Path) -> AppResult<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.len() == 32 => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        _ => Err(INVALID.into()),
    }
}

pub(super) fn copy(source: &Path, destination: &Path) -> AppResult<()> {
    let len = regular(source)?.len();
    let mut src = fs::File::open(source).map_err(|_| INVALID)?;
    let mut dst = fs::File::create_new(destination).map_err(|_| INVALID)?;
    let copied = io::copy(&mut src, &mut dst).map_err(|_| INVALID)?;
    dst.sync_all().map_err(|_| INVALID)?;
    if copied != len || hash(source)? != hash(destination)? {
        return Err(INVALID.into());
    }
    Ok(())
}

fn inventory(root: &Path) -> AppResult<Inventory> {
    let key = root.join(KEY);
    Ok(Inventory {
        version: 1,
        database: hash(&root.join(DATABASE))?,
        key: if key_present(&key)? {
            Some(hash(&key)?)
        } else {
            None
        },
        program: hash(&root.join(PROGRAM))?,
    })
}

pub(super) fn validate(root: &Path) -> AppResult<()> {
    let path = root.join(MANIFEST);
    if regular(&path)?.len() > 1024 {
        return Err(INVALID.into());
    }
    let recorded: Inventory =
        serde_json::from_slice(&fs::read(path).map_err(|_| INVALID)?).map_err(|_| INVALID)?;
    if inventory(root)? != recorded {
        return Err(INVALID.into());
    }
    let db = Connection::open_with_flags(root.join(DATABASE), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| INVALID)?;
    let check: String = db
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|_| INVALID)?;
    if check != "ok" {
        return Err(INVALID.into());
    }
    Ok(())
}

// A distinct read connection sees committed WAL pages while the reservation
// prevents a writer from changing either the checkpoint or the handoff state.
pub(crate) struct Checkpoint {
    directory: tempfile::TempDir,
    _reservation: Connection,
}
impl Checkpoint {
    pub(crate) fn capture(db: &Path, exe: &Path) -> AppResult<Self> {
        regular(db)?;
        let reservation = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|_| INVALID)?;
        reservation
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(|_| INVALID)?;
        let status = release_drain::status(&reservation)?;
        if !status.enabled || status.running != 0 {
            return Err(INVALID.into());
        }
        let mut builder = tempfile::Builder::new();
        builder.prefix(".update-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let directory = builder
            .tempdir_in(db.parent().ok_or(INVALID)?)
            .map_err(|_| INVALID)?;
        let root = directory.path();
        let target = root.join(DATABASE);
        snapshot(db, &target)?;
        fs::OpenOptions::new()
            .write(true)
            .open(&target)
            .and_then(|f| f.sync_all())
            .map_err(|_| INVALID)?;
        let key = db.with_extension("key");
        if key_present(&key)? {
            copy(&key, &root.join(KEY))?
        }
        copy(exe, &root.join(PROGRAM))?;
        let bytes = serde_json::to_vec(&inventory(root)?).map_err(|_| INVALID)?;
        let mut manifest = fs::File::create_new(root.join(MANIFEST)).map_err(|_| INVALID)?;
        manifest
            .write_all(&bytes)
            .and_then(|_| manifest.sync_all())
            .map_err(|_| INVALID)?;
        validate(root)?;
        Ok(Self {
            directory,
            _reservation: reservation,
        })
    }
    pub(crate) fn persist(self) -> PathBuf {
        self.directory.keep()
    }
}
