//! The path must come from the native save dialog. No caller-supplied
//! filesystem path is accepted by the public desktop command.
use super::{ceiling, filter_sql, matches, privacy, Query};
use rusqlite::{params, Transaction};
use serde::ser::{SerializeSeq, Serializer};
use std::{
    io::{BufWriter, Write},
    path::Path,
};

fn failed<T>(_: T) -> String {
    "日志导出失败，请检查保存位置并选择新的 JSON 文件。".into()
}

pub(crate) fn save(
    tx: &Transaction<'_>,
    query: &Query,
    destination: &Path,
) -> Result<usize, String> {
    if !query.valid() || query.snapshot.is_none() {
        return Err("请重新查询日志再导出。".into());
    }
    if !destination
        .extension()
        .and_then(|v| v.to_str())
        .is_some_and(|v| v.eq_ignore_ascii_case("json"))
    {
        return Err(failed(()));
    }
    let (upper, _) = ceiling(tx, query.snapshot.as_deref())
        .map_err(failed)?
        .ok_or("原日志已清空，请重新查询。")?;
    let level = query.level.as_ref().map(ToString::to_string);
    let source = query
        .source
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let text = query.text.as_deref().unwrap_or("").trim().to_lowercase();
    let sql = format!(
        "SELECT id,level,source,message,details,created_at {} ORDER BY created_at DESC,id DESC",
        filter_sql()
    );
    let mut stmt = tx.prepare(&sql).map_err(failed)?;
    let rows = stmt
        .query_map(params![upper, level, source], super::super::read_entry)
        .map_err(failed)?;
    let mut file = tempfile::NamedTempFile::new_in(destination.parent().ok_or_else(|| failed(()))?)
        .map_err(failed)?;
    let mut count = 0;
    {
        let mut writer = BufWriter::new(file.as_file_mut());
        let mut serializer = serde_json::Serializer::new(&mut writer);
        let mut array = serializer.serialize_seq(None).map_err(failed)?;
        for row in rows {
            let entry = privacy::public(row.map_err(failed)?);
            if text.is_empty() || matches(&entry, &text) {
                array.serialize_element(&entry).map_err(failed)?;
                count += 1;
            }
        }
        array.end().map_err(failed)?;
        writer.flush().map_err(failed)?;
    }
    file.as_file().sync_all().map_err(failed)?;
    file.persist_noclobber(destination).map_err(failed)?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logger::{self, LogLevel};

    #[test]
    fn native_log_export_is_filtered_complete_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("summary.json");
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        logger::init_logs_table(&c).unwrap();
        let tx = c.transaction().unwrap();
        for _ in 0..505 {
            logger::warn(&tx, "auth", "PRIVATE_FIXTURE", None);
        }
        logger::info(&tx, "auth", "PRIVATE_FIXTURE", None);
        tx.execute(
            "INSERT INTO logs VALUES('old','warn','auth','PRIVATE_FIXTURE','PRIVATE_FIXTURE',123)",
            [],
        )
        .unwrap();
        let mut q = Query {
            level: Some(LogLevel::Warn),
            text: Some("FAILED".into()),
            source: Some("au".into()),
            limit: Some(10),
            offset: Some(10),
            ..Default::default()
        };
        let page = super::super::page(&tx, &q).unwrap();
        assert_eq!(page.entries.len(), 10);
        q.snapshot = Some(page.snapshot);
        logger::warn(&tx, "auth", "later", None);
        assert_eq!(save(&tx, &q, &target).unwrap(), 506);
        let value = std::fs::read_to_string(&target).unwrap();
        let rows: Vec<logger::LogEntry> = serde_json::from_str(&value).unwrap();
        assert_eq!(rows.len(), 506);
        assert!(!value.contains("PRIVATE_FIXTURE"));
        assert!(rows
            .iter()
            .all(|r| r.level == "warn" && r.message == "login failed"));
        q.text = Some("zero".into());
        assert!(save(&tx, &q, &target).is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), value);
        assert!(save(&tx, &q, &dir.path().join("run.cmd")).is_err());
        logger::clear_logs(&tx).unwrap();
        assert!(save(&tx, &q, &dir.path().join("expired.json")).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
