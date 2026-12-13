//! Manual choices are invocation data, including when a saved session is used.
use super::*;

const CLAW: &str =
    r#"{"payloads":[{"text":"sample"}],"meta":{"agentMeta":{"sessionId":"{{session}}"}}}"#;

#[tokio::test]
async fn manual_model_and_restored_session_are_forwarded_together() {
    let mut stub = Stub::new();
    let auth = Auth::Legacy(None);
    for (kind, id, flag) in [
        (Cursor, "cursor-id", "--resume"),
        (ClaudeCode, ID, "--resume"),
        (OpenCode, "ses_example", "--session"),
        (OpenClaw, "claw-id", "--session-id"),
    ] {
        for session in [None, Some(id)] {
            for model in [None, Some("default"), Some("vendor/custom-v9:beta")] {
                stub.model = model;
                stub.run(
                    SpawnSpec::Builtin(kind),
                    session,
                    &auth,
                    if kind == OpenClaw { CLAW } else { "" },
                    "",
                )
                .await
                .unwrap();
                let args = stub.args();
                if let Some(session) = session {
                    assert!(args.windows(2).any(|p| p == [flag, session]));
                }
                let values = args
                    .windows(2)
                    .filter(|p| p[0] == "--model")
                    .map(|p| p[1].as_str())
                    .collect::<Vec<_>>();
                assert_eq!(
                    values,
                    model
                        .filter(|m| *m != "default")
                        .into_iter()
                        .collect::<Vec<_>>(),
                    "{kind:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn old_option_like_models_cannot_become_cli_arguments() {
    let mut stub = Stub::new();
    for kind in [Codex, ClaudeCode, Cursor, OpenCode, OpenClaw] {
        for invalid in ["--flag", "  --trust ", "bad\nmodel", "name\t"] {
            stub.model = Some(invalid);
            assert!(
                stub.run(SpawnSpec::Builtin(kind), None, &Auth::Native, CLAW, "")
                    .await
                    .is_err(),
                "{kind:?} {invalid:?}"
            );
            assert!(!stub.dir.path().join("argv").exists());
        }
    }
}

#[tokio::test]
async fn manual_model_prevents_an_openclaw_failure_from_becoming_a_successful_response() {
    let mut stub = Stub::new();
    let auth = Auth::Legacy(None);
    let spec = SpawnSpec::Builtin(OpenClaw);
    let fallback = r#"{"payloads":[{"text":"unconfirmed response"}]}"#;
    for (out, err) in [(fallback, "unknown model"), ("", fallback)] {
        stub.model = Some("vendor/selected");
        let failure = stub
            .run(spec.clone(), Some("session-1"), &auth, out, err)
            .await
            .unwrap_err();
        assert_ne!(failure, super::super::INVALID_SESSION);
        assert!(!failure.contains("unconfirmed response"));
        assert!(stub.lines.is_empty());
        assert!(stub
            .args()
            .windows(2)
            .any(|p| p == ["--model", "vendor/selected"]));
    }
    // Unconfigured installations keep their existing stderr compatibility.
    stub.model = None;
    stub.run(spec, None, &auth, "", fallback).await.unwrap();
    assert_eq!(stub.lines, ["unconfirmed response"]);
}
