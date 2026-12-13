//! Revoke shared journals, not another group's runs or isolation receipts.
//! A stale peer must still see collab_request / collab_result and retire its
//! work instead of executing it as an ordinary message.
use super::*;
use serde_json::Value;
use std::collections::BTreeMap;

const JOURNAL: &str = "a2a.context.";

#[derive(Default)]
struct Link {
    source: String,
    target: String,
    parent: Option<String>,
    child: Option<String>,
}

fn refresh_owner(key: &str) -> Option<(&str, &str)> {
    let (mode, rest) = key.strip_prefix("collab.refresh.")?.split_once('.')?;
    if !matches!(mode, "true" | "false") {
        return None;
    }
    let (bytes, tag) = rest.split_once('.')?;
    let (group, tail) = tag.split_at_checked(bytes.parse().ok()?)?;
    Some((group, tail.strip_prefix('.')?))
}

// A damaged journal may be unreadable but still be tied to both projects
// through its internal run receipts. Reject contradictory ownership evidence.
fn receipts(
    tx: &Transaction<'_>,
    group: &str,
    links: &mut BTreeMap<String, Link>,
) -> AppResult<()> {
    let mut stmt = tx
        .prepare(
            "SELECT j.key,t.group_id,e.kind='collab_request' FROM run_events e
         JOIN task_runs t ON t.id=e.run_id
         JOIN app_settings j ON j.key='a2a.context.'||CASE
            WHEN e.kind='collab_sent' THEN e.payload
            WHEN json_valid(e.payload) THEN json_extract(e.payload,'$.sessionId') END
         WHERE e.kind IN ('collab_sent','collab_request','collab_result')",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (key, party, target) = row.map_err(|e| e.to_string())?;
        let link = links.entry(key[JOURNAL.len()..].to_owned()).or_default();
        let owner = if target {
            &mut link.target
        } else {
            &mut link.source
        };
        if owner.is_empty() {
            *owner = party;
        } else if *owner != party && (party == group || owner == group) {
            return Err("协作权限归属不一致，删除已取消。".into());
        }
    }
    Ok(())
}

pub(super) fn collect(
    tx: &Transaction<'_>,
    group: &str,
    remove: &mut BTreeSet<String>,
) -> AppResult<Vec<String>> {
    let mut links = BTreeMap::new();
    let mut affected = BTreeSet::new();
    let mut peers = BTreeSet::new();
    let mut stmt=tx.prepare(
        "SELECT key,value FROM app_settings WHERE key GLOB 'a2a.context.*' AND json_valid(value)"
    ).map_err(|e|e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (key, value) = row.map_err(|e| e.to_string())?;
        let id = &key[JOURNAL.len()..];
        let Ok(v) = serde_json::from_str::<Value>(&value) else {
            continue;
        };
        let source = v["grant"]["source"]["group"].as_str().unwrap_or_default();
        let target = v["target"]["group"].as_str().unwrap_or_default();
        let route = &v["route"];
        if route["remaining"]
            .as_array()
            .is_some_and(|list| list.iter().any(|e| e["group"] == group))
        {
            affected.insert(id.to_owned());
        }
        links.insert(
            id.to_owned(),
            Link {
                source: source.into(),
                target: target.into(),
                parent: route["parent"].as_str().map(str::to_owned),
                child: route["child"].as_str().map(str::to_owned),
            },
        );
    }
    receipts(tx, group, &mut links)?;
    for (id, link) in &links {
        if link.source == group || link.target == group {
            affected.insert(id.clone());
        }
    }
    // The endpoints of a deeper hop may not include the original group.
    // Follow only reciprocal edges through the common intermediate group.
    let mut work: Vec<_> = affected.iter().cloned().collect();
    while let Some(id) = work.pop() {
        let link = &links[&id];
        remove.insert(format!("{JOURNAL}{id}"));
        peers.extend([link.source.clone(), link.target.clone()]);
        for (other, parent) in [(&link.parent, true), (&link.child, false)] {
            let Some(next) = other.as_ref() else { continue };
            let Some(edge) = links.get(next) else {
                continue;
            };
            let valid = if parent {
                !link.source.is_empty()
                    && edge.child.as_ref() == Some(&id)
                    && link.source == edge.target
            } else {
                !link.target.is_empty()
                    && edge.parent.as_ref() == Some(&id)
                    && link.target == edge.source
            };
            if valid && affected.insert(next.clone()) {
                work.push(next.clone());
            }
        }
    }
    let mut stmt = tx
        .prepare("SELECT key,value FROM app_settings WHERE key GLOB 'collab.refresh.*'")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (key, peer) = row.map_err(|e| e.to_string())?;
        let Some((changed, tail)) = refresh_owner(&key) else {
            continue;
        };
        if changed == group
            || peer == group
            || affected.contains(tail)
            || tail
                .strip_suffix(&format!(".{peer}"))
                .is_some_and(|id| affected.contains(id))
        {
            peers.insert(changed.to_owned());
            peers.insert(peer);
            remove.insert(key);
        }
    }
    peers.remove(group);
    let mut active = Vec::new();
    for id in peers {
        if tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM groups WHERE id=?1 AND archived=0)",
                [&id],
                |row| row.get::<_, bool>(0),
            )
            .map_err(|e| e.to_string())?
        {
            active.push(id);
        }
    }
    Ok(active)
}
