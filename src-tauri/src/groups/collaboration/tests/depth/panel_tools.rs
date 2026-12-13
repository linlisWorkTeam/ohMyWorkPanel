use super::*;
use crate::agents::panel_tools::{update, Permissions};

fn permissions(f: &mut Fixture, group: &str, member: &str, cross_group: bool) {
    let tx = f.c.transaction().unwrap();
    update(
        &tx,
        group,
        member,
        Permissions {
            context_lookup: false,
            git_actions: false,
            cross_group,
        },
    )
    .unwrap();
    tx.commit().unwrap();
}

#[test]
fn disabled_source_or_destination_cannot_gain_permission_for_an_old_request() {
    for (group, member) in [("g", "a"), ("h", "b"), ("i", "c")] {
        let mut f = start();
        permissions(&mut f, group, member, false);
        let s = source(&mut f);
        if group == "g" {
            let run = completion::run_by_id(&f.c, &s).unwrap();
            assert!(instructions(&f.c, &run, true).unwrap().is_none());
            assert!(event(&f.c, &s, "collab_grant").unwrap().is_none());
            assert_eq!(environment(&f.c, &s).unwrap(), Some(true));
        } else {
            permissions(&mut f, group, member, true);
        }
        f.finish(&s, ROUTE);
        assert!(cards(&f.c, "h").unwrap().is_empty(), "{group}");
        assert!(!holds(&f.c, "g").unwrap());
        if group == "g" {
            permissions(&mut f, group, member, true);
        }
        // A fresh request may coexist with the previous unavailable card.
        let fresh = source(&mut f);
        let output = f.finish(&fresh, ROUTE);
        let active = cards(&f.c, "g")
            .unwrap()
            .into_iter()
            .find(|c| c.message_id == output)
            .unwrap();
        assert_eq!(active.status, "pending", "{group}");
        assert!(holds(&f.c, "g").unwrap());
    }
}

#[test]
fn disabled_desktop_dispatch_stays_local() {
    let mut f = Fixture::new();
    f.c.execute(
        "UPDATE members SET auth_user_id='seed-user-root' WHERE id='u'",
        [],
    )
    .unwrap();
    permissions(&mut f, "g", "a", false);
    let s = f.send(None);
    assert_eq!(environment(&f.c, &s).unwrap(), Some(false));
    assert!(event(&f.c, &s, "collab_grant").unwrap().is_none());
}

#[test]
fn legacy_requests_require_an_unchanged_destination_permission() {
    for changed in [true, false] {
        let mut f = Fixture::new();
        let s = f.send(Some("member"));
        assert_eq!(f.c.execute("UPDATE run_events SET payload=json_remove(payload,'$.destinations') WHERE run_id=?1 AND kind='collab_grant'",[&s]).unwrap(),1);
        if changed {
            permissions(&mut f, "h", "b", false);
        }
        permissions(&mut f, "h", "b", true);
        f.finish(&s, REQUEST);
        assert_eq!(cards(&f.c, "h").unwrap().is_empty(), changed);
    }
}

#[test]
fn revoked_source_or_intermediate_invalidates_pending_hops_and_releases_hold() {
    for (group, member) in [("g", "a"), ("h", "b"), ("j", "d")] {
        let mut f = start();
        let card = launch(&mut f);
        forward(&mut f, "h", &card.id);
        let child = queued(&f, "i");
        assert!(holds(&f.c, "g").unwrap());
        permissions(&mut f, group, member, false);
        permissions(&mut f, group, member, true);
        f.c = db::open_db(f.file.path()).unwrap();
        let run = completion::run_by_id(&f.c, &child).unwrap();
        assert!(instructions(&f.c, &run, true).is_err());
        assert!(!holds(&f.c, "g").unwrap());
        assert!(retire_invalid(&f.c, &child, true).unwrap());
        assert_eq!(outgoing(&f, "g").status, "unavailable");
        assert_eq!(
            completion::run_by_id(&f.c, &child).unwrap().status,
            "cancelled"
        );
    }
}

#[test]
fn target_revocation_prevents_reading_an_approved_summary() {
    let mut f = Fixture::new();
    let (id, run) = f.request();
    f.finish(&run.id, &accepted(&id));
    let follow = f.task("collab_result");
    permissions(&mut f, "h", "b", false);
    permissions(&mut f, "h", "b", true);
    assert!(instructions(&f.c, &follow, true).is_err());
    assert!(retire_invalid(&f.c, &follow.id, true).unwrap());
    assert!(outgoing(&f, "g").summary.is_none());
}
