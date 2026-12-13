//! Compatibility stubs for old webviews. Keep Tauri argument names and result
//! types, but do not open the database, load a plugin or dispatch a task.

use crate::db::AppResult;
use crate::AppState;
use tauri::{AppHandle, State};

#[tauri::command]
pub async fn create_marketing_campaign(
    input: crate::marketing::CreateCampaignInput,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<crate::marketing::ContentCampaign> {
    let _ = (input, state, app);
    Err(crate::marketing::RETIRED.into())
}

#[tauri::command]
pub fn list_marketing_campaigns(
    group_id: String,
    state: State<'_, AppState>,
) -> AppResult<Vec<crate::marketing::ContentCampaign>> {
    let _ = (group_id, state);
    Err(crate::marketing::RETIRED.into())
}

#[tauri::command]
pub fn get_marketing_campaign(
    campaign_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::marketing::ContentCampaign> {
    let _ = (campaign_id, state);
    Err(crate::marketing::RETIRED.into())
}

#[tauri::command]
pub async fn revise_marketing_campaign(
    campaign_id: String,
    input: crate::marketing::ReviseCampaignInput,
    state: State<'_, AppState>,
    app: AppHandle,
) -> AppResult<crate::marketing::ContentCampaign> {
    let _ = (campaign_id, input, state, app);
    Err(crate::marketing::RETIRED.into())
}

#[tauri::command]
pub fn approve_marketing_campaign(
    campaign_id: String,
    input: crate::marketing::ApproveCampaignInput,
    state: State<'_, AppState>,
) -> AppResult<crate::marketing::ContentCampaign> {
    let _ = (campaign_id, input, state);
    Err(crate::marketing::RETIRED.into())
}

#[tauri::command]
pub fn export_marketing_campaign(
    campaign_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::marketing::CampaignExport> {
    let _ = (campaign_id, state);
    Err(crate::marketing::RETIRED.into())
}
