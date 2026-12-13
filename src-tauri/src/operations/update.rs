//! Desktop update discovery. No network is needed for manifest validation.
use crate::db::AppResult;
use serde_json::Value;
use url::Url;

const LATEST: &str = "https://api.github.com/repos/linlisWorkTeam/ohMyWorkPanel/releases/latest";
const RELEASES: &str = "https://github.com/linlisWorkTeam/ohMyWorkPanel/releases/download";
const LIMIT: usize = 1024 * 1024;
const NO_ASSET: &str = "没有匹配当前系统和架构且摘要完整的安装包。";

#[derive(Clone, Copy)]
pub(crate) enum Platform {
    Windows,
    Linux,
}

impl Platform {
    fn current() -> AppResult<Self> {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("windows", "x86_64") => Ok(Self::Windows),
            ("linux", "x86_64") => Ok(Self::Linux),
            _ => Err(NO_ASSET.into()),
        }
    }

    fn filename(self, version: &str) -> String {
        match self {
            Self::Windows => format!("ohMyWorkPanel_{version}_x64-setup.exe"),
            Self::Linux => format!("ohMyWorkPanel_{version}_x64.AppImage"),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Release {
    pub version: String,
    pub notes: Option<String>,
    pub url: Option<String>,
    pub digest: Option<String>,
}

fn digest(value: &str) -> Option<String> {
    (value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}

fn release_asset(root: &Value, tag: &str, filename: &str) -> Option<(String, String)> {
    let mut matches = root["assets"]
        .as_array()?
        .iter()
        .filter(|a| a["name"] == filename);
    let asset = matches.next()?;
    if matches.next().is_some()
        || asset["state"] != "uploaded"
        || !(1..=1_073_741_824).contains(&asset["size"].as_u64()?)
    {
        return None;
    }
    let hash = digest(asset["digest"].as_str()?.strip_prefix("sha256:")?)?;
    let expected = format!("{RELEASES}/{tag}/{filename}");
    (asset["browser_download_url"] == expected).then_some((expected, hash))
}

// Local manifest files are an explicit developer option. Installer bytes
// must come over HTTPS or from a deliberately selected loopback fixture.
fn location(s: &str, manifest: bool) -> Option<Url> {
    if s.contains('\\') || s.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let url = Url::parse(s).ok()?;
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return None;
    }
    match url.scheme() {
        "https" if url.has_host() => Some(url),
        "http" if matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost")) => Some(url),
        "file" if manifest && !url.has_host() && !url.path().starts_with("//") => Some(url),
        _ => None,
    }
}

fn parse(
    bytes: &[u8],
    source: Option<&str>,
    platform: Platform,
    current: &str,
) -> AppResult<Release> {
    if bytes.len() > LIMIT {
        return Err("更新清单过大。".into());
    }
    let root: Value = serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes))
        .map_err(|_| "更新清单格式无效。")?;
    let custom = source.is_some();
    if !custom && (root["draft"] != false || root["prerelease"] != false) {
        return Err("未找到正式发布。".into());
    }
    let tag = root[if custom { "version" } else { "tag_name" }]
        .as_str()
        .ok_or("更新清单缺少版本。")?;
    let version = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    if version.split('.').count() != 3
        || !version
            .split('.')
            .all(|p| p.parse::<u64>().is_ok() && p.bytes().all(|x| x.is_ascii_digit()))
    {
        return Err("版本号无效。".into());
    }
    let notes = root[if custom { "notes" } else { "body" }]
        .as_str()
        .map(|s| s.chars().take(2048).collect());
    let mut release = Release {
        version: version.into(),
        notes,
        url: None,
        digest: None,
    };
    if !crate::models::is_newer_version(version, current) {
        return Ok(release);
    }
    let (url, hash) = if let Some(source) = source {
        let origin = location(source, true).ok_or("更新源无效。")?;
        let url = location(root["url"].as_str().unwrap_or_default(), false).ok_or(NO_ASSET)?;
        let suffix = match platform {
            Platform::Windows => ".exe",
            Platform::Linux => ".AppImage",
        };
        if !url.path().ends_with(suffix)
            || (url.scheme() == "http" && origin.origin() != url.origin())
        {
            return Err(NO_ASSET.into());
        }
        let hash = root["sha256"].as_str().and_then(digest).ok_or(NO_ASSET)?;
        (url.to_string(), hash)
    } else {
        release_asset(&root, tag, &platform.filename(version)).ok_or(NO_ASSET)?
    };
    release.url = Some(url);
    release.digest = Some(hash);
    Ok(release)
}

fn curl(url: &Url, seconds: u32, bytes: usize) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new("curl");
    cmd.kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .args([
            "--disable",
            "--globoff",
            "--fail",
            "--silent",
            "--user-agent",
            "ohMyWorkPanel-updater",
            "--max-time",
        ])
        .arg(seconds.to_string())
        .arg("--max-filesize")
        .arg(bytes.to_string());
    if url.scheme() == "https" {
        cmd.args([
            "--proto",
            "=https",
            "--location",
            "--max-redirs",
            "5",
            "--proto-redir",
            "=https",
        ]);
    } else {
        cmd.args(["--proto", "=http", "--noproxy", "*"]);
    }
    cmd
}

async fn manifest(url: &Url) -> AppResult<Vec<u8>> {
    const ERR: &str = "无法读取更新清单，请检查来源和网络。";
    if url.scheme() == "file" {
        let path = url.to_file_path().map_err(|_| ERR)?;
        return tokio::task::spawn_blocking(move || {
            use std::io::Read;
            let mut bytes = Vec::new();
            let meta = std::fs::symlink_metadata(&path).map_err(|_| ERR)?;
            if !meta.is_file() || meta.len() > LIMIT as u64 {
                return Err(ERR.into());
            }
            std::fs::File::open(path)
                .map_err(|_| ERR)?
                .take(LIMIT as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| ERR)?;
            Ok(bytes)
        })
        .await
        .map_err(|_| ERR)?;
    }
    use tokio::io::AsyncReadExt;
    let mut child = curl(url, 8, LIMIT)
        .arg("--")
        .arg(url.as_str())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|_| ERR)?;
    let mut bytes = Vec::new();
    child
        .stdout
        .take()
        .ok_or(ERR)?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| ERR)?;
    if bytes.len() > LIMIT || !child.wait().await.map_err(|_| ERR)?.success() {
        return Err(ERR.into());
    }
    Ok(bytes)
}

pub(crate) async fn check(source: Option<&str>, current: &str) -> AppResult<Release> {
    let platform = Platform::current()?;
    let source = source.map(str::trim).filter(|s| !s.is_empty());
    let url = location(source.unwrap_or(LATEST), true)
        .ok_or("请使用 HTTPS 更新源，或手动指定本机测试清单。")?;
    let body = manifest(&url).await?;
    parse(&body, source, platform, current)
}

#[cfg(any(windows, target_os = "linux", test))]
pub(crate) mod checkpoint;
pub(crate) mod package;
#[cfg(any(windows, target_os = "linux", test))]
pub(crate) mod running;
#[cfg(windows)]
pub(crate) mod supervisor;

#[cfg(any(target_os = "linux", test))]
pub(crate) mod appimage;

#[cfg(test)]
mod tests;
