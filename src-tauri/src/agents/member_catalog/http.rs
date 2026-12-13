//! Fetch only the model index. As in the ChatBot adapter, curl receives
//! its secret header over stdin. No project, PATH, .curlrc, proxy, or redirect
//! may change the destination or select the HTTP transport.
use axum::http::Uri;
use serde::Deserialize;
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};

const MAX_BODY: u64 = 1024 * 1024;

pub(super) fn endpoint(base: &str) -> Option<String> {
    if base.len() > 4096
        || !base
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~:/[]".contains(&b))
    {
        return None;
    }
    let uri = base.parse::<Uri>().ok()?;
    let host = uri.host()?;
    let authority = uri.authority()?.as_str();
    let port = uri.port_u16();
    if authority != host && !port.is_some_and(|p| p != 0 && authority == format!("{host}:{p}")) {
        return None;
    }
    let loopback = matches!(host, "127.0.0.1" | "[::1]");
    if !(uri.scheme_str() == Some("https")
        || (uri.scheme_str() == Some("http") && loopback && port.is_some_and(|p| p >= 1024)))
    {
        return None;
    }
    if !(loopback
        || host.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        }))
    {
        return None;
    }
    if uri.path().split('/').any(|s| matches!(s, "." | "..")) || uri.path().contains(['[', ']']) {
        return None;
    }
    Some(format!("{}/models", base.trim_end_matches('/')))
}

#[derive(Deserialize)]
struct Listing {
    data: Vec<Model>,
    error: Option<serde::de::IgnoredAny>,
}
#[derive(Deserialize)]
struct Model {
    id: String,
}

fn parse(response: &[u8], key: &str) -> Option<Vec<String>> {
    let body = response.strip_suffix(b"\n200")?;
    if body.len() as u64 > MAX_BODY {
        return None;
    }
    let listing = serde_json::from_slice::<Listing>(body).ok()?;
    if listing.error.is_some() || listing.data.iter().any(|m| m.id.contains(key)) {
        return None;
    }
    Some(listing.data.into_iter().map(|m| m.id).collect())
}

fn system_curl() -> Option<PathBuf> {
    #[cfg(windows)]
    let program = PathBuf::from(std::env::var_os("SystemRoot")?)
        .join("System32")
        .join("curl.exe");
    #[cfg(not(windows))]
    let program = PathBuf::from("/usr/bin/curl");
    program.is_absolute().then_some(program)
}

pub(super) async fn get(base: &str, key: &str) -> Option<Vec<String>> {
    fetch(base, key, Duration::from_secs(6)).await
}

async fn fetch(base: &str, key: &str, timeout: Duration) -> Option<Vec<String>> {
    let url = endpoint(base)?;
    if key.is_empty() || key.len() > 8192 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let header = serde_json::to_string(&format!("Authorization: Bearer {key}")).ok()?;
    let config = format!("url = \"{url}\"\nheader = {header}\n");
    let program = system_curl()?;
    let mut command = Command::new(&program);
    command.env_clear().current_dir(program.parent()?);
    #[cfg(windows)]
    command
        .env("SystemRoot", program.parent()?.parent()?)
        .creation_flags(0x08000000);
    command
        .args([
            "-q",
            "--silent",
            "--globoff",
            "--noproxy",
            "*",
            "--proto",
            "=http,https",
            "--max-time",
            "5",
            "--write-out",
            "\\n%{http_code}",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    tokio::time::timeout(timeout, async {
        let mut child = command.spawn().ok()?;
        child
            .stdin
            .take()?
            .write_all(config.as_bytes())
            .await
            .ok()?;
        let mut response = Vec::new();
        // Enforce the cap even with chunked transfers or missing Content-Length.
        child
            .stdout
            .take()?
            .take(MAX_BODY + 5)
            .read_to_end(&mut response)
            .await
            .ok()?;
        if response.len() as u64 > MAX_BODY + 4 || !child.wait().await.ok()?.success() {
            return None;
        }
        parse(&response, key)
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unresponsive_loopback_does_not_block_catalog_fallback() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            fetch(&url, "fixture-key", Duration::from_millis(100)),
        )
        .await
        .unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn reject_malformed_oversized_and_secret_echo_even_if_escaped() {
        for content in [
            r#"{"data":[{"id":"a"},{"id":7}]}"#,
            r#"{"data":[{"id":"a"},{"id":"\u0073ecret"}]}"#,
            r#"{"error":{"message":"secret"}}"#,
            r#"{"data":[{"id":"ok"}],"error":"failed"}"#,
            r#"{}"#,
        ] {
            assert!(parse(format!("{content}\n200").as_bytes(), "secret").is_none());
        }
        let huge = format!(
            "{{\"data\":[],\"extra\":\"{}\"}}\n200",
            "a".repeat(MAX_BODY as usize)
        );
        assert!(parse(huge.as_bytes(), "secret").is_none());
    }
}
