//! Re-evaluate the viewer's memberships when delivering each live event.
//! A connection may outlive a group invitation, removal, or role change.
use crate::db;
use rusqlite::{params, Connection};
use serde::Deserialize;

fn shares_group(c: &Connection, user: &str, peer: &str) -> bool {
    user == peer
        || db::is_admin_user(c, user).unwrap_or(false)
        || c.query_row(
            "SELECT EXISTS(SELECT 1 FROM members a JOIN members b ON b.group_id=a.group_id
          WHERE a.auth_user_id=?1 AND b.auth_user_id=?2
            AND a.kind='user' AND b.kind='user' AND a.is_active=1 AND b.is_active=1
            AND COALESCE(a.roster_hidden,0)=0 AND COALESCE(b.roster_hidden,0)=0)",
            params![user, peer],
            |r| r.get(0),
        )
        .unwrap_or(false)
}

pub(crate) fn online(c: &Connection, user: &str, mut peers: Vec<String>) -> Vec<String> {
    peers.retain(|peer| shares_group(c, user, peer));
    peers
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event<'a> {
    kind: &'a str,
    group_id: Option<&'a str>,
    user_id: Option<&'a str>,
}

// Only server-authored presence notifications are unscoped. Heartbeats and
// reconnect hints are sent directly to the connection, outside this channel.
pub(crate) fn visible(c: &Connection, user: &str, payload: &str) -> bool {
    let Ok(event) = serde_json::from_str::<Event>(payload) else {
        return false;
    };
    match (event.kind, event.group_id, event.user_id) {
        // Membership no longer exists at delivery. Only the server-created
        // notification addressed to this former viewer can cross this boundary.
        ("group_deleted", Some(id), Some(viewer)) => !id.is_empty() && viewer == user,
        ("group_deleted", _, _) => false,
        ("presence", None, Some(peer)) => shares_group(c, user, peer),
        (_, Some(id), _) if !id.is_empty() => {
            db::user_can_access_group(c, user, id).unwrap_or(false)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_connection_uses_current_membership_and_does_not_forward_unknown_scopes() {
        let root = tempfile::tempdir().unwrap();
        let p = root.path().join("events.sqlite3");
        db::init_db(&p).unwrap();
        let c = db::open_db(&p).unwrap();
        c.execute_batch("INSERT INTO users(id,username,password_hash,created_at) VALUES('u','alice','!',1),('v','bob','!',1);
        INSERT INTO groups(id,name,workspace_path,owner_member_id,created_at) VALUES('g','team','','a',1);
        INSERT INTO members(id,group_id,kind,display_name,avatar_color,role_description,created_at,auth_user_id)
          VALUES('a','g','user','A','','',1,'u'),('b','g','user','B','','',1,'v');").unwrap();
        let message = r#"{"kind":"message_delta","groupId":"g","delta":"test"}"#;
        let presence = r#"{"kind":"presence","userId":"v","online":true}"#;
        for e in [message, presence] {
            assert!(visible(&c, "u", e));
        }
        assert!(!visible(&c, "u", r#"{"kind":"message_delta"}"#));
        assert!(!visible(&c, "u", "invalid"));
        let deleted = r#"{"kind":"group_deleted","groupId":"gone","userId":"u"}"#;
        assert!(visible(&c, "u", deleted));
        assert!(!visible(&c, "v", deleted));
        assert!(!visible(
            &c,
            "v",
            r#"{"kind":"group_deleted","groupId":"g"}"#
        ));
        let writer = db::open_db(&p).unwrap();
        writer
            .execute("UPDATE members SET roster_hidden=1 WHERE id='a'", [])
            .unwrap();
        for e in [message, presence] {
            assert!(!visible(&c, "u", e));
        }
        assert_eq!(online(&c, "u", vec!["u".into(), "v".into()]), ["u"]);
        assert!(visible(&c, "seed-user-root", message));
        writer
            .execute("UPDATE members SET roster_hidden=0 WHERE id='a'", [])
            .unwrap();
        assert!(visible(&c, "u", message));
    }
}
