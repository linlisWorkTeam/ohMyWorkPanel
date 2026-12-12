//! Build changed directories from the approved object IDs. Unlike write-tree,
// mktree does not take an index lock or update the user's index/cache-tree.
use super::{git_binding::sha, process::Repo, Stage, CHANGED};
use crate::db::AppResult;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const BAD: &str = "暂存区包含冲突或不支持的路径，请处理后重新预览。";
const LIMIT: &str = "暂存路径过多或层级过深，请缩小本次提交范围。";
const RAW_LIMIT: usize = 1024 * 1024;
type Directory = BTreeMap<String, String>;

fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

pub(super) fn safe(path: &str) -> bool {
    !path
        .chars()
        .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && path
            .split('/')
            .all(|s| !matches!(s, "" | "." | "..") && !s.eq_ignore_ascii_case(".git"))
}

pub(super) struct Snapshot {
    pub stage: Stage,
    raw: String,
    changes: Vec<(String, Option<String>)>,
}

impl Snapshot {
    pub(super) fn parse(
        branch: String,
        head: String,
        raw: String,
        identity: String,
    ) -> AppResult<Self> {
        if !raw.is_empty() && !raw.ends_with('\0') {
            return Err(BAD.into());
        }
        let mut files = Vec::new();
        let mut changes = Vec::new();
        let mut records = raw.split_terminator('\0');
        while let Some(meta) = records.next() {
            let path = records.next().filter(|p| safe(p)).ok_or(BAD)?;
            let fields: Vec<_> = meta.split(' ').collect();
            let [_, mode, _, oid, status] = fields.as_slice() else {
                return Err(BAD.into());
            };
            if !sha(oid) || !matches!(*status, "A" | "M" | "D" | "T") {
                return Err(BAD.into());
            }
            let value = match (*mode, *status) {
                ("000000", "D") => None,
                ("100644" | "100755" | "120000", _) => Some(format!("{mode} blob {oid}")),
                ("160000", _) => Some(format!("{mode} commit {oid}")),
                _ => return Err(BAD.into()),
            };
            if files.len() >= 256 || path.len() > 4096 {
                return Err(LIMIT.into());
            }
            files.push(format!("{status} {path}"));
            changes.push((path.to_owned(), value));
        }
        let digest = format!("{identity}:{:x}", Sha256::digest(raw.as_bytes()));
        Ok(Self {
            stage: Stage {
                branch,
                head,
                digest,
                files,
            },
            raw,
            changes,
        })
    }

    pub(super) fn workspace_blobs(&self) -> AppResult<std::collections::BTreeSet<&str>> {
        self.changes
            .iter()
            .filter_map(|(_, v)| v.as_deref())
            .map(|v| {
                v.strip_prefix("100644 blob ")
                    .or_else(|| v.strip_prefix("100755 blob "))
                    .ok_or_else(|| BAD.to_string())
            })
            .collect()
    }

    pub async fn build(&self, repo: &Repo<'_>) -> AppResult<String> {
        let mut dirs: BTreeMap<String, Directory> = BTreeMap::new();
        for (path, _) in &self.changes {
            let mut parent = split(path).0;
            loop {
                dirs.entry(parent.into()).or_default();
                if dirs.len() > 128 {
                    return Err(LIMIT.into());
                }
                if parent.is_empty() {
                    break;
                }
                parent = split(parent).0;
            }
        }
        let original = repo
            .read(
                &["ls-tree", "-r", "-t", "-z", &self.stage.head],
                32 * 1024 * 1024,
            )
            .await?;
        for entry in original.split_terminator('\0') {
            let (value, path) = entry.split_once('\t').ok_or(BAD)?;
            let (dir, name) = split(path);
            if let Some(items) = dirs.get_mut(dir) {
                items.insert(name.into(), value.into());
            }
        }
        for (path, value) in &self.changes {
            let (dir, name) = split(path);
            let items = dirs.get_mut(dir).ok_or(BAD)?;
            if let Some(value) = value {
                items.insert(name.into(), value.clone());
            } else {
                items.remove(name);
            }
        }
        // Each child sorts after its parent. Entries outside affected
        // directories keep the exact original tree objects.
        while let Some((dir, items)) = dirs.pop_last() {
            let (parent, name) = split(&dir);
            if items.is_empty() && !dir.is_empty() {
                let siblings = dirs.get_mut(parent).ok_or(BAD)?;
                if siblings
                    .get(name)
                    .is_some_and(|s| s.starts_with("040000 tree "))
                {
                    siblings.remove(name);
                }
                continue;
            }
            let mut data = String::new();
            for (file, metadata) in items {
                data.push_str(&metadata);
                data.push('\t');
                data.push_str(&file);
                data.push('\0');
            }
            let oid = repo
                .write_object(&["mktree", "-z"], data.as_bytes())
                .await?;
            if dir.is_empty() {
                return Ok(oid);
            }
            dirs.get_mut(parent)
                .ok_or(BAD)?
                .insert(name.into(), format!("040000 tree {oid}"));
        }
        Err(BAD.into())
    }

    pub async fn check_tree(&self, repo: &Repo<'_>, tree: &str) -> AppResult<()> {
        let actual = repo
            .read(
                &[
                    "diff-tree",
                    "-r",
                    "--no-commit-id",
                    "--raw",
                    "--no-abbrev",
                    "--no-renames",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--ignore-submodules=none",
                    "-z",
                    &self.stage.head,
                    tree,
                    "--",
                ],
                RAW_LIMIT,
            )
            .await?;
        if actual != self.raw {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}

impl Repo<'_> {
    pub(super) async fn snapshot(&self) -> AppResult<Snapshot> {
        let branch = self.checkout().await?;
        let head = self.head(&branch).await?;
        let raw = self
            .read(
                &[
                    "diff-index",
                    "--cached",
                    "--raw",
                    "--no-abbrev",
                    "--no-renames",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--ita-invisible-in-index",
                    "--ignore-submodules=none",
                    "-z",
                    &head,
                    "--",
                ],
                RAW_LIMIT,
            )
            .await?;
        Snapshot::parse(branch, head, raw, self.identity()?)
    }

    pub(super) async fn verify(&self, stage: &Stage) -> AppResult<Snapshot> {
        let snapshot = self.snapshot().await?;
        if &snapshot.stage != stage {
            return Err(CHANGED.into());
        }
        Ok(snapshot)
    }
}
