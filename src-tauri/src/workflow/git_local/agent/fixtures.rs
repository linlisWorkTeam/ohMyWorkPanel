//! No environment overrides, user remotes, or inherited Git configuration.
use super::{Group, Path};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{LazyLock, Mutex},
};

type Registry = HashMap<(String, String), PathBuf>;
static REPOS: LazyLock<Mutex<Registry>> = LazyLock::new(Mutex::default);

pub(crate) fn bare(group: &Group, dir: &tempfile::TempDir) -> PathBuf {
    let root = dir.path().canonicalize().unwrap();
    assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    let source = Path::new(&group.workspace_path).canonicalize().unwrap();
    assert!(source.starts_with(&root) && source != root);
    let path = dir.path().join("isolated-bare.git");
    std::fs::create_dir(&path).unwrap();
    super::super::tests::git(&path, &["init", "--bare", "--template=", "-b", "main"]);
    let mut repos = REPOS.lock().unwrap();
    repos.retain(|_, d| d.is_dir());
    repos.insert(
        (group.id.clone(), group.workspace_path.clone()),
        path.clone(),
    );
    path
}

// Git for Windows launches MSYS sh for local file transport. Use the
// built-in helper with a constant receive-pack command inside the fixture
// instead. Do not inherit the source object dir in the receiving process.
#[cfg(windows)]
pub(super) fn endpoint<'a>(
    cmd: &mut tokio::process::Command,
    view: &super::read::View<'_>,
    path: &'a Path,
) -> super::AppResult<&'a std::ffi::OsStr> {
    let info = view.scratch.path().join("objects/info");
    std::fs::create_dir_all(&info).map_err(|e| e.to_string())?;
    std::fs::write(
        info.join("alternates"),
        view.objects.to_str().unwrap().replace('\\', "/"),
    )
    .map_err(|e| e.to_string())?;
    cmd.current_dir(path)
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env("GIT_ALLOW_PROTOCOL", "ext");
    Ok(std::ffi::OsStr::new("ext::git receive-pack ."))
}

#[cfg(not(windows))]
pub(super) fn endpoint<'a>(
    cmd: &mut tokio::process::Command,
    _: &super::read::View<'_>,
    path: &'a Path,
) -> super::AppResult<&'a std::ffi::OsStr> {
    cmd.env("GIT_ALLOW_PROTOCOL", "file");
    Ok(path.as_os_str())
}

pub(super) fn lookup(group: &Group, db: &Path) -> Option<PathBuf> {
    let path = REPOS
        .lock()
        .ok()?
        .get(&(group.id.clone(), group.workspace_path.clone()))?
        .clone();
    let root = path.parent()?.canonicalize().ok()?;
    (db.canonicalize().ok()?.starts_with(&root)
        && path.canonicalize().ok()?.parent()? == root
        && !path.is_symlink())
    .then_some(path)
}
