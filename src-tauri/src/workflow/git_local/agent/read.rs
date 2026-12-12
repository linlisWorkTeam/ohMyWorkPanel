//! Git's own worktree comparison can invoke a configured clean/process
//! filter even with --no-ext-diff --no-textconv. Keep local configuration
//! out of the process entirely, including config includes and hooks.
use super::{AppResult, Group, Path, Request, Stage, UNAVAILABLE};
use crate::{git_inspect, workflow::git_binding::Reader};
use std::{fs, path::PathBuf};

const READ_LIMIT: usize = 4 * 1024 * 1024;
const RESULT_LIMIT: usize = 16 * 1024;

pub(super) struct View<'a> {
    pub(super) reader: Reader<'a>,
    pub(super) scratch: tempfile::TempDir,
    index: PathBuf,
    pub(super) objects: PathBuf,
}

impl<'a> View<'a> {
    pub(super) fn open(g: &'a Group, db: &Path, web: bool, stage: &Stage) -> AppResult<Self> {
        let reader = Reader::open(g, db, web).map_err(|_| UNAVAILABLE)?;
        let (metadata, common) = match &reader {
            Reader::Desktop(path, common) => {
                (git_inspect::worktree_metadata(path)?, common.clone())
            }
            Reader::Web(_) => (
                PathBuf::from("/workspace/.git"),
                PathBuf::from("/workspace/.git"),
            ),
        };
        let scratch = tempfile::tempdir().map_err(|_| UNAVAILABLE)?;
        let root = scratch.path();
        fs::create_dir(root.join("refs")).map_err(|_| UNAVAILABLE)?;
        fs::write(root.join("HEAD"), "ref: refs/heads/unused\n").map_err(|_| UNAVAILABLE)?;
        if stage.head.len() == 64 {
            fs::write(
                root.join("config"),
                "[core]\nrepositoryformatversion=1\n[extensions]\nobjectformat=sha256\n",
            )
            .map_err(|_| UNAVAILABLE)?;
        }
        // The runner drops privileges. Only constant configuration is
        // shared through this extra directory, never a working file.
        #[cfg(target_os = "linux")]
        if web {
            use std::os::unix::fs::PermissionsExt;
            for path in [
                root.to_path_buf(),
                root.join("refs"),
                root.join("HEAD"),
                root.join("config"),
            ] {
                if path.exists() {
                    let mode = if path.is_dir() { 0o755 } else { 0o644 };
                    fs::set_permissions(path, fs::Permissions::from_mode(mode))
                        .map_err(|_| UNAVAILABLE)?;
                }
            }
        }
        Ok(Self {
            reader,
            scratch,
            index: metadata.join("index"),
            objects: common.join("objects"),
        })
    }

    // Ignore repository-local grafts and replacement objects when proving
    // ancestry. No working tree merge, remote lookup, or implicit fetch.
    pub(super) async fn ancestor(&self, base: &str, head: &str) -> AppResult<()> {
        if base == head
            || self
                .read(&["merge-base", "--is-ancestor", base, head])
                .await
                .is_err()
        {
            return Err("仅支持快进到新提交，请先核对分支历史。".into());
        }
        Ok(())
    }

    async fn read(&self, args: &[&str]) -> AppResult<String> {
        let (mut cmd, path) = match &self.reader {
            Reader::Web(runner) => (
                runner
                    .git_view_command(self.scratch.path())
                    .map_err(|_| UNAVAILABLE)?,
                "/git-view",
            ),
            reader => (
                reader.command()?,
                self.scratch.path().to_str().ok_or(UNAVAILABLE)?,
            ),
        };
        Reader::offline(&mut cmd, &format!("--git-dir={path}"));
        cmd.env("GIT_INDEX_FILE", &self.index)
            .env("GIT_OBJECT_DIRECTORY", &self.objects)
            .args([
                "--no-pager",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.quotePath=false",
                "-c",
                "diff.autoRefreshIndex=false",
                "-c",
                "core.commitGraph=false",
            ]);
        Reader::output(cmd, args, READ_LIMIT).await
    }

    async fn diff(&self, head: Option<&str>, names: bool) -> AppResult<String> {
        let mut args = vec![
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--ignore-submodules=all",
            "--ita-invisible-in-index",
        ];
        if names {
            args.push("--name-status");
        }
        if let Some(head) = head {
            args.extend(["--cached", head]);
        }
        args.push("--");
        self.read(&args).await
    }
}

fn bounded(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if out.len() + ch.len_utf8() > RESULT_LIMIT - 32 {
            out.push_str("\n[输出过长，已截断]");
            break;
        }
        if matches!(ch, '\n' | '\t')
            || !(ch.is_control() || matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        {
            out.push(ch);
        }
    }
    out
}

pub(super) async fn result(
    g: &Group,
    db: &Path,
    web: bool,
    stage: &Stage,
    r: &Request,
) -> AppResult<String> {
    let view = View::open(g, db, web, stage)?;
    let mut text = format!("本地分支 {}，HEAD {}\n", stage.branch, stage.head);
    match r {
        Request::Log => {
            let log = view
                .read(&[
                    "log",
                    "-n",
                    "20",
                    "--no-decorate",
                    "--no-notes",
                    "--no-show-signature",
                    "--format=%H%x09%s",
                    &stage.head,
                    "--",
                ])
                .await?;
            text.push_str(&log);
        }
        Request::Diff | Request::Status => {
            let status = matches!(r, Request::Status);
            let (staged, unstaged) = if status {
                (stage.files.join("\n"), view.diff(None, true).await?)
            } else {
                (
                    view.diff(Some(&stage.head), false).await?,
                    view.diff(None, false).await?,
                )
            };
            text.push_str(&format!("已暂存\n{staged}\n未暂存\n{unstaged}"));
            if status {
                let files = view
                    .read(&["ls-files", "--others", "--exclude-standard", "--"])
                    .await?;
                text.push_str(&format!("\n未跟踪\n{files}"));
            }
        }
        _ => return Err(UNAVAILABLE.into()),
    }
    Ok(bounded(&text))
}
