//! Immutable attachments bound to an authorized group message.

#[cfg(test)]
mod tests;
pub mod web;

use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    db::AppResult,
    message_content::{ContentDoc, ContentPart},
};

pub const MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Serialize, Deserialize)]
struct Record {
    group_id: String,
    message_id: String,
    attachment: Attachment,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub attachment: Attachment,
    pub bytes: Vec<u8>,
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn valid_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|value| value.to_string() == id)
}

fn storage(db_path: &Path, create: bool) -> AppResult<PathBuf> {
    let parent = db_path
        .parent()
        .ok_or("缺少应用数据目录")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let root = parent.join("message-deliveries");
    if create && !root.exists() {
        #[cfg(unix)]
        let mut builder = fs::DirBuilder::new();
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        if let Err(error) = builder.create(&root) {
            if error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(error.to_string());
            }
        }
    }
    let metadata = fs::symlink_metadata(&root).map_err(|e| e.to_string())?;
    if !metadata.is_dir()
        || metadata.file_type().is_symlink()
        || root.canonicalize().map_err(|e| e.to_string())? != root
    {
        return Err("附件存储目录无效".into());
    }
    Ok(root)
}

fn create_file(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| e.to_string())?;
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        let _ = fs::remove_file(path);
        return Err(error.to_string());
    }
    Ok(())
}

fn read_file(root: &Path, name: &str, limit: usize) -> AppResult<Vec<u8>> {
    let path = root.join(name);
    if fs::symlink_metadata(&path)
        .map_err(|e| e.to_string())?
        .file_type()
        .is_symlink()
    {
        return Err("附件不能是符号链接".into());
    }
    let file = File::open(&path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return Err("附件类型或长度无效".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err("附件不能有多个硬链接".into());
        }
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        // Validate the opened descriptor, not a pre-open canonical path, so a
        // concurrent symlink replacement cannot redirect the subsequent read.
        let actual = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map_err(|e| e.to_string())?;
        if actual != path {
            return Err("附件描述符不在授权存储位置".into());
        }
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err("附件超过大小上限".into());
    }
    Ok(bytes)
}

fn message_content(conn: &Connection, group: &str, message: &str) -> AppResult<String> {
    conn.query_row(
        "SELECT content FROM messages WHERE id=?1 AND group_id=?2",
        params![message, group],
        |row| row.get(0),
    )
    .optional()
    .map_err(|e| e.to_string())?
    .ok_or_else(|| "找不到授权消息".into())
}

pub fn publish(
    db_path: &Path,
    user: &str,
    group: &str,
    message: &str,
    name: &str,
    bytes: &[u8],
) -> AppResult<Attachment> {
    if name.is_empty()
        || name.len() > 255
        || matches!(name, "." | "..")
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
        || bytes.len() > MAX_BYTES
    {
        return Err("文件名或附件大小无效".into());
    }
    let mut conn = crate::db::open_db(db_path)?;
    let transaction = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    crate::db::require_admin(&transaction, user)?;
    crate::db::require_group_access(&transaction, user, group)?;
    let old = message_content(&transaction, group, message)?;
    let mut doc = crate::message_content::parse_content_doc(&old).unwrap_or_else(|| ContentDoc {
        v: 1,
        parts: vec![ContentPart {
            channel: "final".into(),
            text: old,
        }],
        attachments: Vec::new(),
    });
    if doc.attachments.len() >= 20 {
        return Err("单条消息最多 20 个附件".into());
    }
    let attachment = Attachment {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.into(),
        size: bytes.len() as u64,
        sha256: digest(bytes),
    };
    let root = storage(db_path, true)?;
    let payload = root.join(format!("{}.payload", attachment.id));
    let record_path = root.join(format!("{}.json", attachment.id));
    let record = Record {
        group_id: group.into(),
        message_id: message.into(),
        attachment: attachment.clone(),
    };
    let mut payload_created = false;
    let mut record_created = false;
    let result = (|| {
        create_file(&payload, bytes)?;
        payload_created = true;
        create_file(
            &record_path,
            &serde_json::to_vec(&record).map_err(|e| e.to_string())?,
        )?;
        record_created = true;
        doc.attachments.push(attachment.clone());
        let content = serde_json::to_string(&doc).map_err(|e| e.to_string())?;
        transaction
            .execute(
                "UPDATE messages SET content=?1 WHERE id=?2 AND group_id=?3",
                params![content, message, group],
            )
            .map_err(|e| e.to_string())?;
        transaction.commit().map_err(|e| e.to_string())
    })();
    if let Err(error) = result {
        if payload_created {
            let _ = fs::remove_file(payload);
        }
        if record_created {
            let _ = fs::remove_file(record_path);
        }
        return Err(error);
    }
    Ok(attachment)
}

pub fn download(
    db_path: &Path,
    group: &str,
    message: &str,
    attachment_id: &str,
) -> AppResult<Download> {
    if !valid_id(attachment_id) {
        return Err("附件 ID 无效".into());
    }
    let conn = Connection::open_with_flags(db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    let content = message_content(&conn, group, message)?;
    let doc = crate::message_content::parse_content_doc(&content).ok_or("消息没有附件")?;
    let referenced = doc
        .attachments
        .iter()
        .find(|item| item.id == attachment_id)
        .ok_or("消息未引用此附件")?;
    let root = storage(db_path, false)?;
    let record: Record =
        serde_json::from_slice(&read_file(&root, &format!("{attachment_id}.json"), 8192)?)
            .map_err(|e| e.to_string())?;
    if record.group_id != group || record.message_id != message || &record.attachment != referenced
    {
        return Err("附件与消息不匹配".into());
    }
    let bytes = read_file(&root, &format!("{attachment_id}.payload"), MAX_BYTES)?;
    if bytes.len() as u64 != record.attachment.size || digest(&bytes) != record.attachment.sha256 {
        return Err("附件完整性校验失败".into());
    }
    Ok(Download {
        attachment: record.attachment,
        bytes,
    })
}
