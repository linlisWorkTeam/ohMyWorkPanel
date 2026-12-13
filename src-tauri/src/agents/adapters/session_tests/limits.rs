//! Verify the actual restricted argv, with no CLI installation or network.
use super::*;

#[tokio::test]
async fn limits_survive_each_login_model_effort_and_resume() {
    let mut stub = Stub::new();
    let legacy = Auth::Legacy(Some("fixture-only-token".into()));
    let native = Auth::Native;
    let panel = Auth::Panel {
        url: "https://fixture.invalid/v1".into(),
        key: "fixture-only-token".into(),
    };
    let plain = Auth::Legacy(None);
    for (kind, auth, model, session) in [
        (Codex, &native, "gpt-5", ID),
        (Codex, &panel, "gpt-5", ID),
        (Codex, &legacy, "gpt-5", ID),
        (ClaudeCode, &plain, "sonnet", ID),
        (Cursor, &plain, "auto", "chat-abc"),
    ] {
        let spec = SpawnSpec::Builtin(kind);
        stub.model = Some(model);
        let levels = std::iter::once(None).chain((kind != Cursor).then_some(Some("medium")));
        for level in levels {
            stub.effort = level;
            for requested in [None, Some(session)] {
                stub.restricted = false;
                stub.run(spec.clone(), requested, auth, "", "")
                    .await
                    .unwrap();
                let mut expected = stub.args();
                assert!(expected.iter().any(|arg| arg == model));
                match kind {
                    Codex => {
                        let pos = expected.len() - 1 - usize::from(requested.is_some());
                        expected.splice(
                            pos..pos,
                            [
                                "-c".into(),
                                r#"sandbox_mode="read-only""#.into(),
                                "-c".into(),
                                r#"approval_policy="never""#.into(),
                            ],
                        );
                    }
                    ClaudeCode => {
                        let pos = expected.len() - 1;
                        expected.splice(
                            pos..pos,
                            [
                                "--tools".into(),
                                "Read,Glob,Grep".into(),
                                "--strict-mcp-config".into(),
                            ],
                        );
                    }
                    Cursor => {
                        assert_eq!(expected[0], "--trust");
                        expected[0] = "--mode=ask".into();
                    }
                    _ => unreachable!(),
                }
                stub.restricted = true;
                stub.run(spec.clone(), requested, auth, "", "")
                    .await
                    .unwrap();
                let args = stub.args();
                assert_eq!(args, expected, "{kind:?} {requested:?}");
                assert!(!args.iter().any(|arg| matches!(
                    arg.as_str(),
                    "--trust"
                        | "--full-auto"
                        | "--dangerously-bypass-approvals-and-sandbox"
                        | "--dangerously-skip-permissions"
                )));
            }
        }
    }
}

#[tokio::test]
async fn unsupported_and_shadowed_limits_fail_without_invoking_the_executable() {
    let mut stub = Stub::new();
    stub.restricted = true;
    let auth = Auth::Native;
    for id in ["codex", "claude-code", "cursor"] {
        let shadow = AdapterManifest {
            id: id.into(),
            display_name: String::new(),
            executables: vec!["fixture".into()],
            args: vec!["{prompt}".into()],
            stream: StreamDialect::Jsonl,
            model_flag: None,
            resume_flag: None,
            timeout_secs: None,
        };
        assert!(
            stub.run(SpawnSpec::Manifest(shadow), None, &auth, "", "")
                .await
                .is_err(),
            "{id}"
        );
    }
    for kind in [Mock, OpenCode, OpenClaw, Dsh] {
        assert!(
            stub.run(SpawnSpec::Builtin(kind), None, &auth, "", "")
                .await
                .is_err(),
            "{kind:?}"
        );
    }
    for (kind, model) in [
        (Codex, "--full-auto"),
        (ClaudeCode, "--dangerously-skip-permissions"),
        (Cursor, " --trust "),
    ] {
        stub.model = Some(model);
        assert!(stub
            .run(SpawnSpec::Builtin(kind), None, &auth, "", "")
            .await
            .is_err());
    }
    assert!(!stub.dir.path().join("argv").exists());
}
