use core::fmt;

/// Generic event sender that works with both Tauri AppHandle and WebSocket broadcast.
#[derive(Clone)]
pub enum EventSender {
    #[cfg(feature = "gui")]
    Tauri(tauri::AppHandle),
    Web(tokio::sync::broadcast::Sender<String>),
    /// Explicit local administrator invocation; never consumes shared queues.
    LocalTask,
}

impl fmt::Debug for EventSender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(feature = "gui")]
            EventSender::Tauri(_) => write!(f, "EventSender::Tauri"),
            EventSender::Web(_) => write!(f, "EventSender::Web"),
            EventSender::LocalTask => write!(f, "EventSender::LocalTask"),
        }
    }
}
