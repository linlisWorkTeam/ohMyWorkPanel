//! Offset counts *visible* items, including chunks of oversized entries.
//! Neither private row counts nor an unreadable row affect pagination.
use super::*;

const MAX_PAGE_BYTES: usize = 3500;
const MAX_ITEM_BYTES: usize = MAX_PAGE_BYTES - 64;

struct Page {
    request: Query,
    items: Vec<Value>,
    bytes: usize,
}

impl Page {
    fn new(request: Query) -> Self {
        // Reserve space for kind, items and more, plus a comma per item.
        Self {
            request,
            items: Vec::new(),
            bytes: 64,
        }
    }

    fn matches(&self, text: &str) -> bool {
        self.request.query.is_empty() || text.to_lowercase().contains(&self.request.query)
    }

    // Return true when the first additional visible item establishes 'more'.
    fn push(&mut self, mut item: Value, mut text: &str) -> bool {
        let overhead = item.to_string().len();
        if overhead + 4 > MAX_ITEM_BYTES {
            return false;
        }
        while !text.is_empty() {
            let mut bytes = overhead;
            let mut split = text.len();
            for (at, ch) in text.char_indices() {
                // Non-printing controls except CR, LF and TAB were filtered.
                let cost = match ch {
                    '"' | '\\' | '\n' | '\r' | '\t' => 2,
                    _ => ch.len_utf8(),
                };
                if bytes + cost > MAX_ITEM_BYTES {
                    split = at;
                    break;
                }
                bytes += cost;
            }
            let (chunk, next) = text.split_at(split);
            text = next;
            if self.request.offset > 0 {
                self.request.offset -= 1;
                continue;
            }
            if self.items.len() == self.request.limit as usize
                || (!self.items.is_empty() && self.bytes + bytes + 1 > MAX_PAGE_BYTES)
            {
                return true;
            }
            item["content"] = Value::String(chunk.to_owned());
            self.items.push(item.clone());
            self.bytes += bytes + 1;
        }
        false
    }

    fn knowledge(&mut self, c: &Connection, group: &str) -> AppResult<bool> {
        // Before receipts, a former worker's private notes must not become
        // public merely because the worker has been promoted. Human-authored
        // shares and entries with publication receipts survive role changes.
        let original_admin = crate::workflow::approval::generation(c, group)?.is_empty();
        let mut stmt=c.prepare(
          "SELECT x.id,x.title,x.content,x.tags,
              COALESCE(m.kind='user' OR (?2 AND m.kind IN ('agent','chatbot') AND g.admin_member_id=m.id),0)
           FROM experiences x JOIN groups g ON g.id=x.group_id
           LEFT JOIN members m ON m.id=x.source_member_id AND m.group_id=x.group_id
           WHERE x.group_id=?1 ORDER BY x.updated_at DESC,x.rowid DESC"
        ).map_err(|e|e.to_string())?;
        let rows = stmt
            .query_map(params![group, original_admin], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, bool>(4)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (id, title, content, tags, legacy) = row.map_err(|e| e.to_string())?;
            if ![&title, &content, &tags].iter().any(|s| self.matches(s))
                || !protocol::plain(&title, 120)
                || !protocol::plain(&tags, 240)
                || !protocol::plain(&content, 256 * 1024)
                || !published::public(c, &id, legacy)?
            {
                continue;
            }
            if self.push(json!({"title":title,"content":"","tags":tags}), &content) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn history(&mut self, c: &Connection, t: &TaskRun, version: &str) -> AppResult<bool> {
        // Use message insertion order as well as time. An imported or late
        // message with a backdated timestamp cannot enter an in-flight run.
        // Group once per run, then once per root. Multi-agent messages
        // contribute one original and an ambiguous version denies that root.
        let mut stmt = c.prepare(
            "WITH runs AS (
               SELECT d.root_message_id AS root,
                      SUM(e.kind='user_dispatch') AS ordinary,
                      SUM(e.kind='version_binding')=1 AND
                        MAX(CASE WHEN e.kind='version_binding' AND json_valid(e.payload)
                                 THEN json_extract(e.payload,'$.versionId') END) IS ?3 AS bound,
                      MAX(CASE e.kind
                        WHEN 'user_dispatch' THEN 0
                        WHEN 'version_binding' THEN 0
                        WHEN 'ask_turn' THEN CASE WHEN json_valid(e.payload) THEN json_type(e.payload,'$.active') END IS NOT 'false'
                        WHEN 'handoff_received' THEN CASE WHEN json_valid(e.payload) THEN json_type(e.payload,'$.offerId') END IS NOT 'null'
                        ELSE 1 END) AS reserved
               FROM task_runs d JOIN run_events e ON e.run_id=d.id
               WHERE d.group_id=?1 AND d.parent_run_id IS NULL AND d.depth=0
                 AND e.kind IN ('user_dispatch','version_binding','ask_turn','ask_published','handoff_received',
                                'goal_round','goal_change_grant','wave_step','version_precheck','knowledge_request',
                                'collab_request','collab_result','collab_sent')
               GROUP BY d.id,d.root_message_id
             ), roots AS (
               SELECT root FROM runs GROUP BY root
               HAVING MAX(ordinary)=1 AND MIN(bound)=1 AND MAX(reserved)=0
             )
             SELECT m.content FROM roots JOIN messages m ON m.id=roots.root
             JOIN messages anchor ON anchor.id=?2 AND anchor.group_id=m.group_id
             JOIN members u ON u.id=m.sender_member_id AND u.group_id=m.group_id
             JOIN users account ON account.id=u.auth_user_id
             WHERE m.group_id=?1 AND m.parent_run_id IS NULL AND m.status='completed'
               AND m.rowid<anchor.rowid AND m.created_at<=anchor.created_at
               AND u.kind='user' AND u.is_active=1 AND u.roster_hidden=0
             ORDER BY m.created_at DESC,m.rowid DESC"
        ).map_err(|e|e.to_string())?;
        let rows = stmt
            .query_map(params![t.group_id, t.root_message_id, version], |r| {
                r.get::<_, String>(0)
            })
            .map_err(|e| e.to_string())?;
        for row in rows {
            let raw = row.map_err(|e| e.to_string())?;
            let body = crate::message_content::extract_channel_text(&raw, "final");
            if self.matches(&body)
                && access::user_text(&body)
                && self.push(json!({"content":""}), &body)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

pub(super) fn read(c: &Connection, t: &TaskRun, version: &str, request: Query) -> AppResult<Value> {
    let mut page = Page::new(request);
    let more = if page.request.kind == "history" {
        page.history(c, t, version)?
    } else {
        page.knowledge(c, &t.group_id)?
    };
    Ok(json!({"kind":page.request.kind,"items":page.items,"more":more}))
}
