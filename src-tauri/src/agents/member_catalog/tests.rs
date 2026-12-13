use super::*;

fn cli(adapter: &str) -> Snapshot {
    Snapshot {
        member_id: "m".into(),
        adapter: adapter.into(),
        bot: false,
        endpoint: None,
        secret: None,
        executable: None,
        model: None,
        updated: 1,
    }
}

#[test]
fn native_requires_a_default_desktop_cli_with_no_panel_credentials() {
    for name in ["codex", "opencode", "openclaw", "cursor"] {
        let mut s = cli(name);
        assert!(matches!(s.provider(false), Provider::None));
        assert!(matches!(s.provider(true), Provider::Native));
        s.executable = Some("another/command".into());
        assert!(matches!(s.provider(true), Provider::None));
        s.executable = None;
        s.secret = Some("fixture".into());
        assert!(matches!(s.provider(true), Provider::None));
        s.endpoint = Some("https://example.invalid".into());
        assert!(matches!(s.provider(false), Provider::None));
        assert_eq!(
            matches!(s.provider(true), Provider::Http(_)),
            name == "codex"
        );
    }
    for name in ["claude-code", "dsh", "mock"] {
        assert!(matches!(cli(name).provider(true), Provider::None));
    }
}

#[test]
fn reject_credentials_queries_controls_and_ambiguous_addresses() {
    for bad in [
        "http://example.invalid",
        "http://127.0.0.1",
        "http://127.0.0.1:80",
        "http://127.0.0.1.evil:5000",
        "http://127.0.0.1:12345@elsewhere:12345",
        "http://127.0.0.1:5000/\nheader",
        "file:///local",
        "https://host/v1?key=test",
        "https://host/v1#other",
        "https://u:p@host",
        "https://host/../admin",
        "https://host/%0d",
        "https://host/{one,two}",
        "https://host:99999",
        "https://host/path\\file",
    ] {
        assert!(http::endpoint(bad).is_none(), "{bad}");
    }
    for base in [
        "https://api.example.org/v1",
        "https://svc.example.org:8443/openai",
        "http://127.0.0.1:9876",
        "http://[::1]:4096",
    ] {
        assert_eq!(http::endpoint(base), Some(format!("{base}/models")));
    }
}

#[test]
fn candidates_are_bounded_and_normalized_without_touching_drafts() {
    let mut values = vec![
        "default".into(),
        "bad id".into(),
        "--wrong".into(),
        "".into(),
        "x".repeat(513),
        "first".into(),
    ];
    values.extend((0..600).map(|n| format!("model:{n}")));
    let result = candidates(values);
    assert_eq!(result.len(), 500);
    assert_eq!(result[0], "first");
    assert_eq!(result[499], "model:498");
}
