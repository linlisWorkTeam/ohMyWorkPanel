//! Runtime observability, operational jobs, keep-alive, and release draining.

#[cfg(any(feature = "gui", test))]
pub(crate) mod desktop;
pub mod host;
pub mod keepalive;
pub mod logger;
pub mod metrics;
pub mod monitor;
pub mod notifications;
pub mod ops;
pub mod release_drain;
pub mod runtime;

#[cfg(any(feature = "gui", test))]
pub(crate) mod update;
