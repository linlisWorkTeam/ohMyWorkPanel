//! A network command is created only for a single approved destination.
//! No Git URL, refspec, option, or credential is accepted from an Agent.
use super::{read::View, AppResult, Group, Path, Stage, UNAVAILABLE};
use crate::workflow::{git_binding::Reader, git_local::destination};
use serde::{Deserialize, Serialize};
use std::{ffi::OsStr, process::Stdio};
use tokio::process::Command;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) enum Destination {
    Https(destination::Target),
    #[cfg(test)]
    Bare(std::path::PathBuf),
}

pub(super) fn resolve(g: &Group, db: &Path, web: bool) -> AppResult<Destination> {
    if web {
        let Reader::Web(runner) = Reader::open(g, db, true)? else {
            return Err(UNAVAILABLE.into());
        };
        runner.check_git_push()?;
    }
    #[cfg(test)]
    if !web {
        if let Some(path) = super::fixtures::lookup(g, db) {
            return Ok(Destination::Bare(path));
        }
    }
    destination::resolve(g, web).map(Destination::Https)
}

impl Destination {
    pub(super) fn url(&self) -> &str {
        match self {
            Self::Https(d) => &d.url,
            #[cfg(test)]
            Self::Bare(_) => "https://fixture.invalid/repo.git",
        }
    }

    fn command(&self, g: &Group, db: &Path, web: bool, view: &View<'_>) -> AppResult<Command> {
        if self != &resolve(g, db, web)? {
            return Err(UNAVAILABLE.into());
        }
        let (mut cmd, dir) = match &view.reader {
            Reader::Desktop(_, _) => {
                let root = view.scratch.path();
                let mut cmd = view.reader.command()?;
                cmd.current_dir(root)
                    .env("HOME", root)
                    .env("USERPROFILE", root)
                    .env("XDG_CONFIG_HOME", root)
                    .env("GIT_OBJECT_DIRECTORY", &view.objects);
                (cmd, root.to_str().ok_or(UNAVAILABLE)?)
            }
            Reader::Web(runner) => {
                let mut cmd = runner
                    .git_push_command(view.scratch.path())
                    .map_err(|_| UNAVAILABLE)?;
                cmd.env("GIT_OBJECT_DIRECTORY", "/workspace");
                (cmd, "/git-view")
            }
        };
        Reader::offline(&mut cmd, &format!("--git-dir={dir}"));
        let endpoint: &OsStr = match self {
            Self::Https(d) => {
                if !d.url.starts_with("https://") {
                    return Err(UNAVAILABLE.into());
                }
                let auth = d.authorization(g, web)?;
                https(&mut cmd, &d.url, auth.as_deref())?;
                // Tests may only exercise the file transport to a registered,
                // disposable bare repository, never a configured remote.
                if cfg!(test) {
                    return Err(UNAVAILABLE.into());
                }
                d.url.as_ref()
            }
            #[cfg(test)]
            Self::Bare(path) => super::fixtures::endpoint(&mut cmd, view, path)?,
        };
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .args([
                "--no-pager",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.commitGraph=false",
                "-c",
                "push.autoSetupRemote=false",
                "-c",
                "push.gpgSign=false",
                "push",
                "--no-force",
                "--no-follow-tags",
                "--recurse-submodules=no",
                "--",
            ])
            .arg(endpoint);
        Ok(cmd)
    }

    pub(super) async fn send(
        &self,
        g: &Group,
        db: &Path,
        web: bool,
        stage: &Stage,
        name: &str,
        before: impl FnOnce() -> AppResult<()> + Send,
    ) -> AppResult<()> {
        let view = View::open(g, db, web, stage)?;
        let mut cmd = self.command(g, db, web, &view)?;
        cmd.arg(format!("{}:refs/heads/{name}", stage.head));
        before()?;
        if !cmd.status().await.is_ok_and(|status| status.success()) {
            return Err("无法确认推送结果，请先在目标仓库人工核对。".into());
        }
        Ok(())
    }
}

fn https(cmd: &mut Command, url: &str, auth: Option<&str>) -> AppResult<()> {
    cmd.env("GIT_ALLOW_PROTOCOL", "https")
        .env("GCM_INTERACTIVE", "Never")
        .args([
            "-c",
            "http.followRedirects=false",
            "-c",
            "http.sslVerify=true",
            "-c",
            "credential.helper=",
            "-c",
            "credential.interactive=false",
            "-c",
            "http.proxy=",
            "-c",
            "http.emptyAuth=false",
        ]);
    if let Some(header) = auth {
        if !header.starts_with("Authorization: ") || header.chars().any(char::is_control) {
            return Err(UNAVAILABLE.into());
        }
        // Never put credentials into argv, a setting file, stderr or a result.
        cmd.env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", format!("http.{url}.extraHeader"))
            .env("GIT_CONFIG_VALUE_0", header);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authorization_is_exactly_scoped_and_never_in_argv() {
        let mut cmd = Command::new("git");
        let url = "https://fixture.invalid/only.git";
        let marker = "Authorization: Basic fake-opaque-test-token";
        https(&mut cmd, url, Some(marker)).unwrap();
        let args: Vec<_> = cmd.as_std().get_args().filter_map(|s| s.to_str()).collect();
        assert!([
            "credential.helper=",
            "http.followRedirects=false",
            "http.sslVerify=true"
        ]
        .iter()
        .all(|s| args.contains(s)));
        assert!(!args.iter().any(|s| s.contains("fake-opaque")));
        let env: std::collections::BTreeMap<_, _> = cmd
            .as_std()
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_str()?, v?.to_str()?)))
            .collect();
        assert_eq!(env["GIT_CONFIG_KEY_0"], format!("http.{url}.extraHeader"));
        assert_eq!(env["GIT_ALLOW_PROTOCOL"], "https");
        assert_eq!(env["GIT_CONFIG_VALUE_0"], marker);
        assert!(https(&mut cmd, url, Some("Authorization: xyz\nextra")).is_err());
    }
}
