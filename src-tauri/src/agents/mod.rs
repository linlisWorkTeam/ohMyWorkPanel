//! Agent configuration, runtime catalogs, and CLI adapter implementations.

pub(crate) mod adapters;
pub mod agent_config;
pub(crate) mod availability;
pub(crate) mod cli_limits;
pub(crate) mod cli_switch;
#[cfg(any(feature = "gui", test))]
pub(crate) mod desktop_setup;
pub(crate) mod effort;
pub(crate) mod member_catalog;
pub mod model_catalog;
pub(crate) mod model_choice;
pub(crate) mod panel_tools;
pub(crate) mod worker_profile;
