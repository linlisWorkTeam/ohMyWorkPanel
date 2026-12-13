use super::{open_db, AppResult, AppState, State};
use crate::{
    accounts::desktop,
    operations::notifications::{self, Item, Mark},
};

#[tauri::command]
pub async fn list_notifications(state: State<'_, AppState>) -> AppResult<Vec<Item>> {
    access(&state, None).await
}

#[tauri::command]
pub async fn read_notifications(state: State<'_, AppState>, mark: Mark) -> AppResult<Vec<Item>> {
    access(&state, Some(mark)).await
}

async fn access(state: &AppState, mark: Option<Mark>) -> AppResult<Vec<Item>> {
    let path = state.db_path.clone();
    tokio::task::spawn_blocking(move || {
        let mut c = open_db(&path)?;
        let behavior = if mark.is_some() {
            rusqlite::TransactionBehavior::Immediate
        } else {
            rusqlite::TransactionBehavior::Deferred
        };
        let tx = c
            .transaction_with_behavior(behavior)
            .map_err(|e| e.to_string())?;
        if !matches!(desktop::startup(&tx)?, desktop::Startup::Ready { .. }) {
            return Err("请先完成本机管理员初始化。".into());
        }
        let items = notifications::feed(&tx, None, mark)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(items)
    })
    .await
    .map_err(|_| "通知暂时不可用。".to_string())?
}

#[tauri::command]
pub async fn notification_target(
    state: State<'_, AppState>,
    id: String,
) -> AppResult<notifications::Target> {
    let path = state.db_path.clone();
    tokio::task::spawn_blocking(move || {
        let mut c = open_db(&path)?;
        let tx = c.transaction().map_err(|e| e.to_string())?;
        if !matches!(desktop::startup(&tx)?, desktop::Startup::Ready { .. }) {
            return Err("请先完成本机管理员初始化。".into());
        }
        notifications::target(&tx, None, &id)?.ok_or_else(|| "该通知已失效。".to_string())
    })
    .await
    .map_err(|_| "通知暂时不可用。".to_string())?
}
