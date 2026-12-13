//! Bounded, read-only context for authorized project chat. The caller
//! holds the write transaction that also consumes this read in the run.
mod access;
mod page;
mod published;

use super::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub(in crate::groups) use access::grant;
pub(super) use published::receipt;

const COMMAND: &str = "!context-read";
const INVALID: &str = "检索指令格式不正确，请按本群项目知识或本版本用户原文的格式重新请求。";
const DENIED: &str = "当前任务无权检索，或项目成员、版本、任务已经变化，请重新发送需求。";

// Redact possible fragments sooner than we would authorize a request. Even
// a malformed response, a fenced block or an incomplete stream may contain
// internal parameters. Ordinary discussion of the protocol remains readable.
pub(crate) fn fragment(text: &str) -> bool {
    text.lines()
        .map(str::trim_start)
        .any(|line| !line.is_empty() && (line.starts_with(COMMAND) || COMMAND.starts_with(line)))
}
pub(crate) fn control(text: &str) -> bool {
    text.lines()
        .any(|line| line.trim_start().starts_with(COMMAND))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Query {
    kind: String,
    query: String,
    #[serde(default)]
    offset: u32,
    #[serde(default = "default_limit")]
    limit: u8,
}
fn default_limit() -> u8 {
    5
}

fn parse(output: &str) -> AppResult<Query> {
    let line = output
        .strip_suffix("\r\n")
        .or_else(|| output.strip_suffix('\n'))
        .unwrap_or(output);
    let raw = line.strip_prefix("!context-read ").ok_or(INVALID)?;
    if !raw.starts_with('{') || raw.len() > 4096 || raw.contains(['\n', '\r']) {
        return Err(INVALID.into());
    }
    let mut request: Query = serde_json::from_str(raw).map_err(|_| INVALID)?;
    request.query = request.query.trim().to_lowercase();
    if !matches!(request.kind.as_str(), "knowledge" | "history")
        || (request.kind == "knowledge" && request.query.is_empty())
        || !protocol::plain(&request.query, 200)
        || request.query.chars().any(char::is_control)
        || !(1..=10).contains(&request.limit)
    {
        return Err(INVALID.into());
    }
    Ok(request)
}

fn digest(input: &Value) -> String {
    format!("{:x}", Sha256::digest(input.to_string()))
}

pub(crate) fn fingerprint(text: &str) -> AppResult<String> {
    Ok(digest(&json!(parse(text)?)))
}

pub(crate) fn eligible(c: &Connection, run: &TaskRun, web: bool) -> AppResult<bool> {
    Ok(access::authorized(c, run, web)?.is_some())
}

pub(crate) fn fetch(c: &Connection, run: &TaskRun, web: bool, output: &str) -> AppResult<Value> {
    let version = access::authorized(c, run, web)?.ok_or(DENIED)?;
    let request = parse(output)?;
    page::read(c, run, &version, request)
}
