//! Git references are verified read-only and persisted per project version.
use super::versions;
use crate::{
    adapters::runner::RunnerWorkspace,
    db::{self, AppResult},
    git_inspect::{desktop_repository, local_entry, GitCommitInfo, GitSnapshot, GitTagInfo},
    models::Group,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Component, Path},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Binding {
    pub kind: String,
    pub value: String,
    pub sha: String,
}

const INVALID: &str = "请输入真实标签、分支短名或完整提交 SHA。";
const UNAVAILABLE: &str = "无法读取当前工作区的本地 Git 仓库，或引用不对应有效提交。";

pub(super) fn sha(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(super) fn valid(kind: &str, value: &str) -> bool {
    match kind {
        "commit" => sha(value),
        "tag" | "branch" => {
            !value.is_empty()
                && value.len() <= 255
                && !matches!(value, "v0.0.0-draft" | "HEAD" | "@")
                && !value.starts_with('-')
                && !value.starts_with("refs/")
                && !value.contains("..")
                && !value.ends_with('.')
                && value
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '+' | '@'))
                && value
                    .split('/')
                    .all(|s| !s.is_empty() && !s.starts_with('.') && !s.ends_with(".lock"))
        }
        _ => false,
    }
}
impl Binding {
    fn valid(&self) -> bool {
        valid(&self.kind, &self.value)
            && sha(&self.sha)
            && (self.kind != "commit" || self.value == self.sha)
    }
}

fn prefix(group: &str) -> String {
    format!("version.git.bound.{}.{group}.", group.len())
}

/// Keep legacy fields readable but require both this record and the matching
/// version row before exposing a previously confirmed binding.
pub(crate) fn bindings(conn: &Connection, group_id: &str) -> AppResult<HashMap<String, Binding>> {
    let mut stmt = conn.prepare(
      "SELECT v.id,v.kind,v.git_tag,v.git_sha,s.value FROM project_versions v JOIN app_settings s
       ON s.key=?1||v.id WHERE v.group_id=?2 AND v.git_sha IS NOT NULL
       AND typeof(s.value)='text' AND length(s.value)<=4096"
    ).map_err(|e| e.to_string())?;
    let mut rows = stmt
        .query(rusqlite::params![prefix(group_id), group_id])
        .map_err(|e| e.to_string())?;
    let mut result = HashMap::new();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let id: String = row.get(0).map_err(|e| e.to_string())?;
        let kind: String = row.get(1).map_err(|e| e.to_string())?;
        let tag: Option<String> = row.get(2).map_err(|e| e.to_string())?;
        let sha: String = row.get(3).map_err(|e| e.to_string())?;
        let raw: String = row.get(4).map_err(|e| e.to_string())?;
        if let Ok((g, v, b)) = serde_json::from_str::<(String, String, Binding)>(&raw) {
            if g == group_id
                && id == v
                && b.valid()
                && b.kind == kind
                && b.sha == sha
                && tag.as_ref() == (kind == "tag").then_some(&b.value)
            {
                result.insert(id, b);
            }
        }
    }
    Ok(result)
}

pub(crate) fn save(
    conn: &Connection,
    version_id: &str,
    binding: Option<&Binding>,
) -> AppResult<()> {
    versions::write(conn, |conn| {
        let version = versions::require_current(conn, version_id)?;
        let key = prefix(&version.group_id) + version_id;
        let (kind, tag, commit) = match binding {
            Some(b) if b.valid() => {
                let payload = serde_json::to_string(&(&version.group_id, version_id, b))
                    .map_err(|e| e.to_string())?;
                db::set_setting_str(conn, &key, &payload)?;
                (
                    b.kind.as_str(),
                    (b.kind == "tag").then_some(&b.value),
                    Some(&b.sha),
                )
            }
            Some(_) => return Err(INVALID.into()),
            None => {
                conn.execute("DELETE FROM app_settings WHERE key=?1", [key])
                    .map_err(|e| e.to_string())?;
                ("draft", None, None)
            }
        };
        let changed = conn
            .execute(
                "UPDATE project_versions SET kind=?1,git_tag=?2,git_sha=?3,updated_at=?4
             WHERE id=?5 AND group_id=?6 AND status<>'released' AND released_at IS NULL",
                rusqlite::params![kind, tag, commit, db::now(), version_id, version.group_id],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Err("无法更新当前版本的 Git 关联。".into());
        }
        Ok(())
    })
}

pub(super) enum Reader<'a> {
    Desktop(&'a Path, std::path::PathBuf),
    Web(RunnerWorkspace),
}

impl<'a> Reader<'a> {
    pub(super) fn open(group: &'a Group, db_path: &Path, web: bool) -> AppResult<Self> {
        let path = Path::new(&group.workspace_path);
        if !path.is_absolute()
            || path.parent().is_none()
            || path.components().any(|c| matches!(c, Component::ParentDir))
        {
            return Err(UNAVAILABLE.into());
        }
        if web {
            return RunnerWorkspace::open(&group.id, path, None, db_path)
                .map(Self::Web)
                .map_err(|_| "请检查该群的 Web Runner 工作区授权。".into());
        }
        Ok(Self::Desktop(path, desktop_repository(path)?))
    }

    pub(super) fn command(&self) -> AppResult<Command> {
        match self {
            Self::Web(runner) => runner.git_command(),
            Self::Desktop(path, _) => {
                let name = if cfg!(windows) { "git.exe" } else { "git" };
                let git = std::env::split_paths(&std::env::var_os("PATH").ok_or(UNAVAILABLE)?)
                    .filter(|d| d.is_absolute())
                    .map(|d| d.join(name))
                    .find(|p| p.is_file())
                    .ok_or("未找到本机 Git。")?;
                let mut cmd = Command::new(git);
                cmd.current_dir(path).env_clear();
                #[cfg(windows)]
                {
                    cmd.creation_flags(0x08000000);
                    if let Some(root) = std::env::var_os("SystemRoot") {
                        cmd.env("SystemRoot", root);
                    }
                }
                Ok(cmd)
            }
        }
    }

    pub(super) fn offline(cmd: &mut Command, dir: &str) {
        cmd.kill_on_drop(true)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("LC_ALL", "C")
            .args([
                dir,
                "--work-tree=.",
                "-c",
                "protocol.allow=never",
                "-c",
                "core.fsmonitor=false",
            ]);
    }

    async fn read(&self, args: &[&str], limit: usize) -> AppResult<String> {
        let mut cmd = self.command()?;
        Self::offline(
            &mut cmd,
            if matches!(self, Self::Web(_)) {
                "--git-dir=.git/"
            } else {
                "--git-dir=.git"
            },
        );
        Self::output(cmd, args, limit).await
    }

    pub(super) async fn output(cmd: Command, args: &[&str], limit: usize) -> AppResult<String> {
        let out = Self::bytes(cmd, args, limit).await?;
        String::from_utf8(out).map_err(|_| UNAVAILABLE.to_owned())
    }

    pub(super) async fn bytes(mut cmd: Command, args: &[&str], limit: usize) -> AppResult<Vec<u8>> {
        let mut child = cmd
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| UNAVAILABLE)?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or(UNAVAILABLE)?
            .take(limit as u64 + 1);
        timeout(Duration::from_secs(5), async {
            let mut out = Vec::new();
            stdout
                .read_to_end(&mut out)
                .await
                .map_err(|_| UNAVAILABLE)?;
            if out.len() > limit {
                return Err("Git 输出过长。".to_owned());
            }
            if !child.wait().await.map_err(|_| UNAVAILABLE)?.success() {
                return Err(UNAVAILABLE.to_owned());
            }
            Ok(out)
        })
        .await
        .map_err(|_| "本地 Git 校验超时。")?
    }

    async fn commit(&self, kind: &str, value: &str) -> AppResult<String> {
        // Resolve the exact ref first. rev-parse alone also tries alternative
        // namespaces when the requested ref does not exist.
        let oid = if kind == "commit" {
            value.to_ascii_lowercase()
        } else {
            let reference = format!(
                "refs/{}/{value}",
                if kind == "branch" { "heads" } else { "tags" }
            );
            if let Self::Desktop(_, common) = self {
                let mut file = common.clone();
                for part in reference.split('/') {
                    file.push(part);
                    local_entry(&file)?;
                }
            }
            self.read(&["show-ref", "--verify", "--hash", &reference], 128)
                .await?
                .trim()
                .to_owned()
        };
        if !sha(&oid) {
            return Err(UNAVAILABLE.into());
        }
        if let Self::Desktop(_, common) = self {
            let dir = common.join("objects").join(&oid[..2]);
            local_entry(&dir)?;
            local_entry(&dir.join(&oid[2..]))?;
        }
        let actual = self
            .read(
                &[
                    "rev-parse",
                    "--verify",
                    "--end-of-options",
                    &format!("{oid}^{{commit}}"),
                ],
                128,
            )
            .await?;
        let actual = actual.trim();
        if !sha(actual) || (kind != "tag" && actual != oid) {
            return Err(UNAVAILABLE.into());
        }
        Ok(actual.to_owned())
    }
}

pub(crate) async fn resolve(
    group: &Group,
    db_path: &Path,
    web: bool,
    kind: &str,
    value: &str,
) -> AppResult<Binding> {
    if !valid(kind, value) {
        return Err(INVALID.into());
    }
    let sha = Reader::open(group, db_path, web)?
        .commit(kind, value)
        .await?;
    Ok(Binding {
        kind: kind.into(),
        value: if kind == "commit" {
            sha.clone()
        } else {
            value.into()
        },
        sha,
    })
}

pub(crate) async fn web_snapshot(group: &Group, db_path: &Path) -> AppResult<GitSnapshot> {
    snapshot(&Reader::open(group, db_path, true)?).await
}

async fn snapshot(reader: &Reader<'_>) -> AppResult<GitSnapshot> {
    let raw=reader.read(&["for-each-ref","--count=100","--sort=-creatordate",
        "--format=%(refname:strip=2)%00%(objecttype)%00%(objectname)%00%(*objecttype)%00%(*objectname)%00%(creatordate:iso-strict)%00%(subject)",
        "refs/tags"],128*1024).await?;
    let mut tags = Vec::new();
    for line in raw.lines() {
        let cols: Vec<_> = line.split('\0').collect();
        let [name, kind, oid, peeled_kind, peeled_oid, date, subject] = cols.as_slice() else {
            continue;
        };
        let commit = match (*kind, *peeled_kind) {
            ("commit", _) => *oid,
            ("tag", "commit") => *peeled_oid,
            _ => continue,
        };
        if !valid("tag", name) || !sha(commit) {
            continue;
        }
        tags.push(GitTagInfo {
            name: name.to_string(),
            sha: commit.into(),
            date: Some(date.to_string()),
            subject: Some(subject.chars().take(512).collect()),
            is_virtual: false,
        });
    }
    let raw = reader
        .read(
            &[
                "log",
                "--no-show-signature",
                "--no-notes",
                "--format=%H%x00%s",
                "-n",
                "20",
                "HEAD",
                "--",
            ],
            64 * 1024,
        )
        .await?;
    let recent_commits: Vec<_> = raw
        .lines()
        .filter_map(|line| {
            let (id, subject) = line.split_once('\0')?;
            sha(id).then(|| GitCommitInfo {
                sha: id.into(),
                subject: subject.chars().take(512).collect(),
            })
        })
        .collect();
    let head_sha = recent_commits.first().map(|item| item.sha.clone());
    let matches = tags
        .first()
        .is_some_and(|tag| Some(&tag.sha) == head_sha.as_ref());
    Ok(GitSnapshot {
        is_git_repo: true,
        head_sha,
        head_matches_latest_tag: matches,
        finish_last_round: matches,
        tags,
        recent_commits,
        error: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        db,
        workflow::{get_version, versions},
    };
    use std::{fs, process::Command};
    use tempfile::TempDir;

    fn setup() -> (TempDir, Connection, Group, String) {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("app.sqlite3");
        let project = root.path().join("repo");
        fs::create_dir(&project).unwrap();
        db::init_db(&path).unwrap();
        let conn = db::open_db(&path).unwrap();
        conn.execute(
            "INSERT INTO groups(id,name,workspace_path,owner_member_id,admin_member_id,group_kind,is_system,created_at)
            VALUES ('g','G',?1,'owner','admin','project',0,1),('h','H',?1,'peer','admin2','project',0,1)",
            [project.to_str().unwrap()]).unwrap();
        versions::ensure_initial(&conn, "g").unwrap();
        versions::ensure_initial(&conn, "h").unwrap();
        let id = versions::current(&conn, "g").unwrap().unwrap();
        let group = db::get_group(&conn, "g").unwrap();
        (root, conn, group, id)
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgSign=false",
                "-c",
                "tag.gpgSign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?} {:?}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }
    fn repo(dir: &Path) -> String {
        git(dir, &["init", "-b", "main"]);
        git(dir, &["commit", "--allow-empty", "-m", "first"]);
        git(dir, &["tag", "-a", "same", "-m", "tag"]);
        git(dir, &["rev-parse", "HEAD"])
    }

    #[tokio::test]
    async fn exact_namespaces_peel_tags_and_recheck_moved_branch() {
        let (root, _conn, g, _) = setup();
        let p = Path::new(&g.workspace_path);
        let db = root.path().join("app.sqlite3");
        let first = repo(p);
        let view = snapshot(&Reader::open(&g, &db, false).unwrap())
            .await
            .unwrap();
        assert_eq!(view.tags[0].name, "same");
        assert_eq!(view.tags[0].sha, first);
        assert!(view.finish_last_round);
        git(p, &["branch", "same"]);
        let before = resolve(&g, &db, false, "branch", "same").await.unwrap();
        assert_eq!(before.sha, first);
        git(p, &["commit", "--allow-empty", "-m", "second"]);
        git(p, &["branch", "-f", "same", "HEAD"]);
        assert_eq!(
            resolve(&g, &db, false, "tag", "same").await.unwrap().sha,
            first
        );
        assert_eq!(
            resolve(&g, &db, false, "branch", "same").await.unwrap().sha,
            git(p, &["rev-parse", "HEAD"])
        );
        assert_eq!(
            resolve(&g, &db, false, "commit", &first).await.unwrap().sha,
            first
        );
        let tag = git(p, &["rev-parse", "refs/tags/same"]);
        for (kind, value) in [
            ("commit", &first[..12]),
            ("commit", tag.as_str()),
            ("commit", "HEAD"),
            ("tag", "--all"),
            ("tag", "same^{commit}"),
            ("branch", "same~1"),
            ("branch", "refs/heads/same"),
            ("branch", "../other"),
            ("branch", "same@{0}"),
            ("tag", "same\n"),
            ("branch", "same:sub"),
            ("tag", "missing"),
            ("branch", "@"),
            ("tag", "v0.0.0-draft"),
            ("file", "same"),
        ] {
            assert!(
                resolve(&g, &db, false, kind, value).await.is_err(),
                "{kind} {value:?}"
            );
        }
    }

    #[tokio::test]
    async fn linked_desktop_checkout_requires_an_intact_two_way_registration() {
        let (root, _conn, mut g, _) = setup();
        let p = root.path().join("repo");
        let db = root.path().join("app.sqlite3");
        let first = repo(&p);
        git(
            &p,
            &[
                "worktree",
                "add",
                "--no-checkout",
                "-b",
                "linked",
                "../linked",
            ],
        );
        let linked = root.path().join("linked");
        g.workspace_path = linked.to_str().unwrap().into();
        assert!(crate::git_inspect::inspect_uncached(&linked).is_git_repo);
        assert_eq!(
            resolve(&g, &db, false, "tag", "same").await.unwrap().sha,
            first
        );
        assert_eq!(
            resolve(&g, &db, false, "branch", "linked")
                .await
                .unwrap()
                .sha,
            first
        );
        assert!(resolve(&g, &db, true, "branch", "linked").await.is_err());
        let meta = p.join(".git/worktrees/linked");
        let common = fs::read(meta.join("commondir")).unwrap();
        fs::write(meta.join("commondir"), "..").unwrap();
        assert!(resolve(&g, &db, false, "tag", "same").await.is_err());
        fs::write(meta.join("commondir"), common).unwrap();
        fs::write(meta.join("gitdir"), p.join(".git").to_str().unwrap()).unwrap();
        assert!(!crate::git_inspect::inspect_uncached(&linked).is_git_repo);
        assert!(resolve(&g, &db, false, "tag", "same").await.is_err());
    }

    #[tokio::test]
    async fn no_host_fallback_parent_discovery_or_redirected_git_directory() {
        let (root, _conn, mut g, _) = setup();
        let repo_dir = root.path().join("repo");
        let db = root.path().join("app.sqlite3");
        repo(&repo_dir);
        assert!(resolve(&g, &db, true, "tag", "same").await.is_err());
        assert!(web_snapshot(&g, &db).await.is_err());
        let sub = repo_dir.join("child");
        fs::create_dir(&sub).unwrap();
        g.workspace_path = sub.to_str().unwrap().to_string();
        assert!(resolve(&g, &db, false, "tag", "same").await.is_err());
        fs::write(sub.join(".git"), "gitdir: ../.git\n").unwrap();
        assert!(resolve(&g, &db, false, "tag", "same").await.is_err());
        fs::remove_file(sub.join(".git")).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("../.git", sub.join(".git")).unwrap();
            assert!(resolve(&g, &db, false, "tag", "same").await.is_err());
        }
    }

    #[test]
    fn rollback_and_foreign_envelopes_never_promote_unconfirmed_versions() {
        let (_root, conn, _, id) = setup();
        let b = Binding {
            kind: "tag".into(),
            value: "v2".into(),
            sha: "a".repeat(40),
        };
        let key = prefix("g") + &id;
        conn.execute_batch("CREATE TRIGGER no_bind BEFORE UPDATE ON project_versions BEGIN SELECT RAISE(ABORT,'blocked'); END;").unwrap();
        assert!(save(&conn, &id, Some(&b)).is_err());
        assert!(db::get_setting_str(&conn, &key).unwrap().is_none());
        assert!(get_version(&conn, &id).unwrap().git_sha.is_none());
        conn.execute_batch("DROP TRIGGER no_bind;").unwrap();
        save(&conn, &id, Some(&b)).unwrap();
        for invalid in [
            serde_json::to_string(&("h", &id, &b)).unwrap(),
            serde_json::to_string(&("g", "wrong", &b)).unwrap(),
            "not-json".to_string(),
        ] {
            db::set_setting_str(&conn, &key, &invalid).unwrap();
            assert!(bindings(&conn, "g").unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn bounded_output_and_reserved_name_cannot_be_used_as_evidence() {
        let (root, _conn, g, _) = setup();
        let p = Path::new(&g.workspace_path);
        repo(p);
        git(p, &["tag", "v0.0.0-draft"]);
        let db = root.path().join("app.sqlite3");
        let reader = Reader::open(&g, &db, false).unwrap();
        assert!(reader.read(&["rev-parse", "HEAD"], 8).await.is_err());
        assert!(resolve(&g, &db, false, "tag", "v0.0.0-draft")
            .await
            .is_err());
        let view = snapshot(&reader).await.unwrap();
        assert_eq!(view.tags.len(), 1);
        assert_eq!(view.tags[0].name, "same");
    }

    #[test]
    fn linked_versions_survive_reopen_keep_scope_and_lock_after_release() {
        let (root, conn, _, id) = setup();
        let b = Binding {
            kind: "tag".into(),
            value: "v1".into(),
            sha: "a".repeat(40),
        };
        conn.execute(
            "UPDATE project_versions SET kind='tag',git_sha=?1,git_tag='v1'",
            [&b.sha],
        )
        .unwrap();
        assert!(bindings(&conn, "g").unwrap().is_empty());
        save(&conn, &id, Some(&b)).unwrap();
        drop(conn);
        let conn = db::open_db(&root.path().join("app.sqlite3")).unwrap();
        assert_eq!(bindings(&conn, "g").unwrap().get(&id), Some(&b));
        assert!(bindings(&conn, "h").unwrap().is_empty());
        let branch = Binding {
            kind: "branch".into(),
            value: "main".into(),
            sha: b.sha.clone(),
        };
        save(&conn, &id, Some(&branch)).unwrap();
        let v = get_version(&conn, &id).unwrap();
        assert_eq!(v.kind, "branch");
        assert!(v.git_tag.is_none());
        assert_eq!(v.git_sha.as_ref(), Some(&b.sha));
        save(&conn, &id, None).unwrap();
        let v = get_version(&conn, &id).unwrap();
        assert_eq!(v.kind, "draft");
        assert!(v.git_tag.is_none() && v.git_sha.is_none());
        assert!(bindings(&conn, "g").unwrap().is_empty());
        save(&conn, &id, Some(&b)).unwrap();
        conn.execute(
            "UPDATE project_versions SET status='released' WHERE id=?1",
            [&id],
        )
        .unwrap();
        assert!(save(&conn, &id, None).is_err());
        assert!(save(&conn, &id, Some(&branch)).is_err());
        assert_eq!(bindings(&conn, "g").unwrap().get(&id), Some(&b));
        conn.execute(
            "UPDATE project_versions SET git_tag='other' WHERE id=?1",
            [&id],
        )
        .unwrap();
        assert!(bindings(&conn, "g").unwrap().is_empty());
    }
}
