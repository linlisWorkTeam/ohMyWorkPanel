//! Explicit desktop requests only. No cache, discovery in a project, shell,
//! or command output in diagnostics. A failed query requests static fallback.
use crate::agents::adapters::{process::Tree, AdapterKind};
use std::{process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command};

mod codex;
mod ids;
mod paths;
pub(super) use ids::cursor;
use paths::{resolve, Executable};
#[cfg(test)]
mod tests;

const MAX_BYTES: u64 = 1024 * 1024;
const MAX_ITEMS: usize = 500;
const DEADLINE: Duration = Duration::from_secs(8);

pub(crate) async fn native_models(adapter: &str) -> Vec<String> {
    if !matches!(adapter, "cursor" | "opencode" | "openclaw" | "codex") {
        return Vec::new();
    }
    let Ok(kind) = AdapterKind::parse(adapter) else {
        return Vec::new();
    };
    let find = tokio::task::spawn_blocking(move || {
        let path = std::env::var_os("PATH")?;
        let cwd = std::env::current_dir().ok()?;
        let dirs = std::env::split_paths(&path).collect::<Vec<_>>();
        resolve(kind.candidate_executables(), &dirs, &paths::trusted(), &cwd)
    });
    let Ok(Ok(Some(exe))) = tokio::time::timeout(Duration::from_secs(1), find).await else {
        return Vec::new();
    };
    query(adapter, &exe, DEADLINE).await
}

async fn query(adapter: &str, executable: &Executable, limit: Duration) -> Vec<String> {
    tokio::time::timeout(limit, collect(adapter, executable))
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

async fn collect(adapter: &str, exe: &Executable) -> Option<Vec<String>> {
    let args: &[&str] = match adapter {
        "cursor" => &["--list-models"],
        "opencode" => &["models"],
        "openclaw" => &["models", "list", "--json"],
        "codex" => &["app-server"],
        _ => return None,
    };
    let dir = tempfile::tempdir().ok()?;
    let mut cmd = Command::new(&exe.program);
    cmd.current_dir(dir.path())
        .args(args)
        // An installed Node launcher may resolve another binary.
        .env("PATH", &exe.search)
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .env("NO_COLOR", "1")
        .stdin(if adapter == "codex" {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut tree = Tree::prepare(&mut cmd).ok()?;
    let mut child = cmd.spawn().ok()?;
    tree.attach(&child).ok()?;
    let mut pipe = child.stdout.take()?.take(MAX_BYTES + 1);
    let models = if adapter == "codex" {
        codex::read(&mut pipe, child.stdin.take()?).await?
    } else {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes).await.ok()?;
        if pipe.limit() == 0 {
            return None;
        }
        ids::parse(adapter, std::str::from_utf8(&bytes).ok()?)?
    };
    if pipe.limit() == 0 || !child.wait().await.ok()?.success() {
        return None;
    }
    Some(models)
}
