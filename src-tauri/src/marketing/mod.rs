pub const RETIRED: &str = "项目宣传功能已停用。";

mod context;
mod models;
mod repository;
pub(crate) mod retirement;
mod service;
mod validator;

pub use context::collect_repository_snapshot;
pub use models::*;
pub use repository::{get_campaign, list_campaigns};
pub use service::{
    approve_campaign, create_campaign, expand_internal_prompt, export_campaign, on_run_terminal,
    revise_campaign,
};
pub use validator::{validate_brief, validate_drafts};
