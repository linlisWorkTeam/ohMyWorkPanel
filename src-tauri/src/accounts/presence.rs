use super::auth::{SessionError, WebSession};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Default)]
struct Online {
    sockets: usize,
    http_until: i64,
    // A late close from a replaced session must never decrement its successor.
    digest: String,
    claims: Option<super::auth::Claims>,
}

impl Online {
    fn active(&self, now: i64) -> bool {
        self.sockets > 0 || self.http_until > now
    }
}

/// Multiple tabs share one session. HTTP-only clients use a TTL heartbeat.
#[derive(Default)]
pub struct PresenceRegistry {
    entries: Mutex<HashMap<String, Online>>,
}

pub(crate) enum Activity {
    Socket,
    Heartbeat(i64),
}

impl PresenceRegistry {
    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, Online>> {
        self.entries.lock().unwrap_or_else(|err| err.into_inner())
    }

    // Serialize session validation, the presence transition and its announcement
    // with a force-logout commit. A heartbeat queued before revocation cannot
    // restore stale presence, and a new login can publish only after cleanup.
    pub(crate) fn record(
        &self,
        conn: &rusqlite::Connection,
        session: &WebSession,
        activity: Activity,
        online: impl FnOnce(),
    ) -> Result<(), SessionError> {
        let mut entries = self.entries();
        session.check(conn)?;
        let now = now_ms();
        let entry = entries.entry(session.claims.sub.clone()).or_default();
        let was = entry.active(now);
        if entry.digest != session.digest {
            *entry = Online {
                digest: session.digest.clone(),
                claims: Some(session.claims.clone()),
                ..Default::default()
            };
        }
        match activity {
            Activity::Socket => entry.sockets += 1,
            Activity::Heartbeat(ttl) => entry.http_until = now.saturating_add(ttl),
        }
        if !was {
            online();
        }
        Ok(())
    }

    pub(crate) fn close_socket(&self, session: &WebSession, offline: impl FnOnce()) {
        let mut entries = self.entries();
        let id = &session.claims.sub;
        if let Some(entry) = entries.get_mut(id) {
            if entry.digest != session.digest {
                return;
            }
            entry.sockets = entry.sockets.saturating_sub(1);
            if !entry.active(now_ms()) {
                entries.remove(id);
                offline();
            }
        }
    }

    pub(crate) fn clear_on_commit(
        &self,
        user: &str,
        tx: rusqlite::Transaction<'_>,
        offline: impl FnOnce(),
    ) -> rusqlite::Result<()> {
        let mut entries = self.entries();
        tx.commit()?;
        if entries
            .remove(user)
            .is_some_and(|entry| entry.active(now_ms()))
        {
            offline();
        }
        Ok(())
    }

    pub fn connect(&self, user_id: &str) -> bool {
        if user_id.is_empty() {
            return false;
        }
        let mut entries = self.entries();
        let entry = entries.entry(user_id.into()).or_default();
        entry.sockets += 1;
        entry.sockets == 1
    }

    pub fn disconnect(&self, user_id: &str) -> bool {
        let mut entries = self.entries();
        let Some(entry) = entries.get_mut(user_id) else {
            return false;
        };
        if entry.sockets == 0 {
            return false;
        }
        entry.sockets -= 1;
        let last = entry.sockets == 0;
        if !entry.active(now_ms()) {
            entries.remove(user_id);
        }
        last
    }

    pub fn touch_http(&self, user_id: &str, ttl_ms: i64) -> bool {
        if user_id.is_empty() || ttl_ms <= 0 {
            return false;
        }
        let mut entries = self.entries();
        let now = now_ms();
        let entry = entries.entry(user_id.into()).or_default();
        let was = entry.active(now);
        entry.http_until = now.saturating_add(ttl_ms);
        !was
    }

    // Copy one candidate per user. Never hold the presence lock during
    // database revalidation, or acquire it while holding a read transaction.
    pub(crate) fn candidates(&self) -> Vec<WebSession> {
        let now = now_ms();
        self.entries()
            .values()
            .filter(|entry| entry.active(now))
            .filter_map(|entry| {
                Some(WebSession {
                    claims: entry.claims.clone()?,
                    digest: entry.digest.clone(),
                })
            })
            .collect()
    }

    pub fn online_user_ids(&self) -> Vec<String> {
        let mut entries = self.entries();
        let now = now_ms();
        entries.retain(|_, entry| entry.active(now));
        let mut ids: Vec<_> = entries.keys().cloned().collect();
        ids.sort();
        ids
    }

    pub fn is_online(&self, user_id: &str) -> bool {
        self.entries()
            .get(user_id)
            .is_some_and(|entry| entry.active(now_ms()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refcount_connect_disconnect() {
        let p = PresenceRegistry::default();
        assert!(p.connect("u1"));
        assert!(!p.connect("u1"));
        assert!(p.is_online("u1"));
        assert!(!p.disconnect("u1"));
        assert!(p.is_online("u1"));
        assert!(p.disconnect("u1"));
        assert!(!p.is_online("u1"));
    }

    #[test]
    fn http_ttl_marks_online_then_expires() {
        let p = PresenceRegistry::default();
        assert!(p.touch_http("u2", 80));
        assert!(!p.touch_http("u2", 80));
        assert!(p.is_online("u2"));
        assert_eq!(p.online_user_ids(), vec!["u2".to_string()]);
        std::thread::sleep(std::time::Duration::from_millis(120));
        assert!(!p.is_online("u2"));
        assert!(p.online_user_ids().is_empty());
    }

    #[test]
    fn http_and_websocket_merge() {
        let p = PresenceRegistry::default();
        p.connect("ws");
        p.touch_http("http", 60_000);
        let ids = p.online_user_ids();
        assert_eq!(ids, vec!["http".to_string(), "ws".to_string()]);
    }
}
