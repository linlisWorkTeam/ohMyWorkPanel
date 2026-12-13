//! Test harness entry for scripted administrator decisions. Never compiled
//! into the desktop or Web package.
use crate as ohmyworkpanel_lib;
use std::sync::OnceLock;

include!("../main_server.rs");

static PROVIDER: OnceLock<String> = OnceLock::new();

pub(crate) fn transport(
    c: &rusqlite::Connection,
    mut member: crate::models::Member,
) -> db::AppResult<crate::models::Member> {
    if member.adapter.as_deref() == Some("mock") {
        if let Some(url) = PROVIDER.get() {
            if db::get_agent_api_url(c, &member.id)?.as_ref() == Some(url) {
                member.adapter = Some("chatbot-custom".into());
            }
        }
    }
    Ok(member)
}

fn endpoint(port: &str) -> Option<String> {
    let port = port.parse::<std::num::NonZeroU16>().ok()?;
    Some(format!("http://127.0.0.1:{port}/v1"))
}

#[test]
fn loopback() {
    assert_eq!(
        endpoint("1234").as_deref(),
        Some("http://127.0.0.1:1234/v1")
    );
    for invalid in ["", "0", "65536", "1/path", "other:80"] {
        assert!(endpoint(invalid).is_none());
    }
    let Ok(port) = env::var("OHMYWORKPANEL_TEST_PROVIDER") else {
        return;
    };
    assert_eq!(env::var("OHMYWORKPANEL_LOOPBACK_ONLY").as_deref(), Ok("1"));
    let cwd = env::current_dir().unwrap().canonicalize().unwrap();
    assert!(cwd
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("panel-smoke-"));
    assert_eq!(
        PathBuf::from(env::var_os("OHMYWORKPANEL_DATA_DIR").unwrap())
            .canonicalize()
            .unwrap(),
        cwd.join("data")
    );
    PROVIDER.set(endpoint(&port).unwrap()).unwrap();
    main();
}
