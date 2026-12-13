//! Minimal newline-delimited stdio handshake. Request only visible models.
//! No threads, turns, provider probes, login or configuration RPCs.
use super::{ids, MAX_ITEMS};
use serde_json::{json, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::ChildStdin;

async fn send(input: &mut ChildStdin, message: Value) -> Option<()> {
    let mut line = serde_json::to_vec(&message).ok()?;
    line.push(b'\n');
    input.write_all(&line).await.ok()
}

async fn reply(pipe: &mut (impl AsyncBufRead + Unpin), id: u32) -> Option<Value> {
    // The outer reader has one byte budget across all replies and pages.
    for _ in 0..32 {
        let mut line = String::new();
        pipe.read_line(&mut line).await.ok()?;
        let mut msg: Value = serde_json::from_str(&line).ok()?;
        if msg.get("id").is_none() && msg.get("method").is_some_and(Value::is_string) {
            continue;
        }
        if msg.get("id")? != id || msg.get("method").is_some() || msg.get("error").is_some() {
            return None;
        }
        return msg
            .get_mut("result")
            .filter(|v| v.is_object())
            .map(Value::take);
    }
    None
}

pub(super) async fn read(
    pipe: impl AsyncRead + Unpin,
    mut input: ChildStdin,
) -> Option<Vec<String>> {
    let mut pipe = BufReader::new(pipe);
    let hello = json!({
        "method": "initialize", "id": 1,
        "params": {
            "clientInfo": {
                "name":"ohmyworkpanel", "title":"ohMyWorkPanel",
                "version":env!("CARGO_PKG_VERSION")
            }
        }
    });
    send(&mut input, hello).await?;
    reply(&mut pipe, 1).await?;
    send(&mut input, json!({"method":"initialized","params":{}})).await?;
    let mut params = json!({"limit":100,"includeHidden":false});
    let mut models = Vec::new();
    for id in 2..10 {
        send(
            &mut input,
            json!({"method":"model/list","id":id,"params":params}),
        )
        .await?;
        let page = reply(&mut pipe, id).await?;
        for name in ids::codex(page.get("data")?.as_array()?) {
            if !models.contains(&name) {
                models.push(name)
            }
            if models.len() == MAX_ITEMS {
                break;
            }
        }
        match page.get("nextCursor") {
            None | Some(Value::Null) => break,
            Some(_) if models.len() == MAX_ITEMS => break,
            Some(Value::String(cursor))
                if !cursor.is_empty()
                    && cursor.len() <= 1024
                    && params.get("cursor").and_then(Value::as_str) != Some(cursor.as_str()) =>
            {
                params["cursor"] = Value::String(cursor.clone());
            }
            _ => return None,
        }
    }
    // EOF ends the stdio session. Drain to avoid stalling a child on shutdown.
    drop(input);
    tokio::io::copy(&mut pipe, &mut tokio::io::sink())
        .await
        .ok()?;
    Some(models)
}
