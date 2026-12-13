//! Fold only the selected runs' trusted callbacks, without loading message
//! bodies or fetching one delivery card per run.
use super::{AppResult, Connection, InvocationFold};

#[derive(Default, Clone, Copy)]
pub(crate) struct Usage {
    pub tokens: Option<u64>,
    pub usd_micros: Option<u64>,
    pub complete_cost: bool,
}

impl InvocationFold {
    fn usage(&self) -> Usage {
        let usd_micros = match (self.previous_cost, self.adapter.usd_micros) {
            (Some(previous), Some(current)) => Some(previous.saturating_add(current)),
            (a, b) => a.or(b),
        };
        Usage {
            tokens: self.tokens(),
            usd_micros,
            complete_cost: !self.missing_cost && self.adapter.usd_micros.is_some(),
        }
    }
}

pub(crate) fn measured_tokens(
    conn: &Connection,
    ids: &[String],
    mut known: impl FnMut(&str, u64),
) -> AppResult<()> {
    measured_usage(conn, ids, |id, values| {
        if let Some(value) = values.tokens {
            known(id, value);
        }
    })
}

pub(crate) fn measured_usage(
    conn: &Connection,
    ids: &[String],
    mut known: impl FnMut(&str, Usage),
) -> AppResult<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let selected = serde_json::to_string(ids).map_err(|e| e.to_string())?;
    let mut stmt = conn
        .prepare(
            "SELECT t.id,t.group_id,t.agent_member_id,m.id,e.kind,e.payload
             FROM task_runs t
             JOIN messages m ON m.id=t.output_message_id AND m.parent_run_id=t.id
                            AND m.group_id=t.group_id AND m.sender_member_id=t.agent_member_id
             JOIN run_events e ON e.run_id=t.id AND e.kind IN ('delivery_adapter','context_read')
             WHERE t.id IN (SELECT value FROM json_each(?1))
             ORDER BY t.id,e.seq,e.rowid",
        )
        .map_err(|e| e.to_string())?;
    let mut rows = stmt.query([selected]).map_err(|e| e.to_string())?;
    let mut current = String::new();
    let mut fold = InvocationFold::default();
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let field = |index: usize| {
            row.get_ref(index)
                .map_err(|e| e.to_string())?
                .as_str()
                .map_err(|e| e.to_string())
        };
        let id = field(0)?;
        if current != id {
            if !current.is_empty() {
                known(&current, fold.usage());
            }
            current.clear();
            current.push_str(id);
            fold = InvocationFold::default();
        }
        if let Ok(payload) = field(5) {
            fold.observe(field(1)?, field(2)?, field(3)?, field(4)?, payload);
        }
    }
    if !current.is_empty() {
        known(&current, fold.usage());
    }
    Ok(())
}
