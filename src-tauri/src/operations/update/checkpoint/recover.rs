//! Run only after the original application has stopped. Keep the write
//! reservation until the installer exits. Never trust its status alone.
use super::*;

#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Installed,
    RolledBack,
}

pub(in crate::operations::update) fn replace(
    source: &Path,
    path: &Path,
    digest: &str,
    program: bool,
) -> AppResult<()> {
    if !matches!(fs::symlink_metadata(path),Ok(m) if m.is_file())
        && !matches!(fs::symlink_metadata(path),Err(e) if e.kind()==io::ErrorKind::NotFound)
    {
        return Err(INVALID.into());
    }
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(INVALID)?).map_err(|_| INVALID)?;
    let mut src = fs::File::open(source).map_err(|_| INVALID)?;
    io::copy(&mut src, &mut tmp).map_err(|_| INVALID)?;
    #[cfg(unix)]
    if program {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o700))
            .map_err(|_| INVALID)?;
    }
    #[cfg(not(unix))]
    let _ = program;
    tmp.as_file().sync_all().map_err(|_| INVALID)?;
    if hash(tmp.path())? != digest {
        return Err(INVALID.into());
    }
    tmp.persist(path).map_err(|_| INVALID)?;
    Ok(())
}

pub(super) fn matches_db(db: &Path, root: &Path, original: &Inventory) -> AppResult<bool> {
    regular(db)?;
    let dir = tempfile::tempdir_in(root).map_err(|_| INVALID)?;
    let target = dir.path().join(DATABASE);
    snapshot(db, &target)?;
    Ok(hash(&target)? == original.database)
}

fn matches_key(path: &Path, original: &Inventory) -> bool {
    match &original.key {
        Some(expected) => hash(path).as_ref() == Ok(expected),
        None => key_present(path) == Ok(false),
    }
}

pub(super) fn restore_db(db: &Path, root: &Path, original: &Inventory) -> AppResult<()> {
    // Use SQLite's own writer lock and journal handling whenever possible.
    // A missing database can only be replaced if no sidecars survive.
    match fs::symlink_metadata(db) {
        Ok(m) if m.is_file() => {
            let mut conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_WRITE)
                .map_err(|_| INVALID)?;
            conn.restore(
                DatabaseName::Main,
                root.join(DATABASE),
                None::<fn(rusqlite::backup::Progress)>,
            )
            .map_err(|_| INVALID)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            for suffix in ["-wal", "-shm", "-journal"] {
                let mut path = db.as_os_str().to_owned();
                path.push(suffix);
                if Path::new(&path).try_exists().map_err(|_| INVALID)? {
                    return Err(INVALID.into());
                }
            }
            replace(&root.join(DATABASE), db, &original.database, false)?;
        }
        _ => return Err(INVALID.into()),
    }
    if !matches_db(db, root, original)? {
        return Err(INVALID.into());
    }
    Ok(())
}

impl Checkpoint {
    pub(crate) fn attempt(
        &self,
        db: &Path,
        exe: &Path,
        install: impl FnOnce() -> bool,
    ) -> AppResult<Outcome> {
        let root = self.directory.path();
        let key = db.with_extension("key");
        validate(root)?;
        let original = inventory(root)?;
        if hash(exe)? != original.program
            || !matches_key(&key, &original)
            || !matches_db(db, root, &original)?
        {
            return Err(INVALID.into());
        }
        let success = install();
        validate(root)?;
        if inventory(root)? != original {
            return Err(INVALID.into());
        }
        let program = hash(exe).ok();
        let old = program.as_ref() == Some(&original.program);
        let key_ok = matches_key(&key, &original);
        let db_state = matches_db(db, root, &original);
        if success && program.is_some() && !old && key_ok && db_state == Ok(true) {
            return Ok(Outcome::Installed);
        }

        if !old {
            replace(&root.join(PROGRAM), exe, &original.program, true)?;
        }
        if !key_ok {
            if let Some(expected) = &original.key {
                replace(&root.join(KEY), &key, expected, false)?;
            } else {
                regular(&key)?;
                fs::rename(&key, root.join("unexpected.key")).map_err(|_| INVALID)?;
            }
        }
        if db_state != Ok(true) {
            // A transient read error (such as no space for the verification
            // snapshot) does not authorize writing over the live database.
            if db_state.is_err() && db.try_exists().map_err(|_| INVALID)? {
                return Err(INVALID.into());
            }
            self._reservation
                .execute_batch("ROLLBACK")
                .map_err(|_| INVALID)?;
            restore_db(db, root, &original)?;
        }
        if hash(exe)? != original.program || !matches_key(&key, &original) {
            return Err(INVALID.into());
        }
        Ok(Outcome::RolledBack)
    }
}
