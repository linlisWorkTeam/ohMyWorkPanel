//! The stub records the actual argv, not a preview or shell string.
use super::*;

#[tokio::test]
async fn explicit_effort_reaches_each_supported_cli_once_and_preserves_the_model() {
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
        (OpenCode, &plain, "provider/team/model", "ses_test1"),
    ] {
        let spec = SpawnSpec::Builtin(kind);
        stub.model = Some(model);
        for requested in [None, Some(session)] {
            stub.effort = None;
            stub.run(spec.clone(), requested, auth, "", "")
                .await
                .unwrap();
            let base = stub.args();
            let default = auth
                .args("task words", Some(model))
                .map(|args| crate::adapters::codex::resume(args, requested))
                .unwrap_or_else(|| spec.build_args("task words", requested, Some(model)));
            assert_eq!(base, default);
            assert!(base.iter().any(|word| word == model));
            for effort in ["low", "medium", "high"] {
                stub.effort = Some(effort);
                stub.run(spec.clone(), requested, auth, "", "")
                    .await
                    .unwrap();
                let mut expected = base.clone();
                match kind {
                    Codex => {
                        let tail = expected.len() - 1 - usize::from(requested.is_some());
                        expected.splice(
                            tail..tail,
                            ["-c".into(), format!(r#"model_reasoning_effort="{effort}""#)],
                        );
                    }
                    ClaudeCode => {
                        let tail = expected.len() - 1;
                        expected.splice(tail..tail, ["--effort".into(), effort.into()]);
                    }
                    OpenCode => {
                        let flag = expected.iter().position(|v| v == "--model").unwrap();
                        expected[flag + 1] = format!("{model}#{effort}");
                    }
                    _ => unreachable!(),
                }
                assert_eq!(stub.args(), expected, "{kind:?} {effort}");
                assert!(!expected
                    .iter()
                    .any(|word| word.contains("fixture-only-token")));
            }
        }
    }
}

#[tokio::test]
async fn invalid_effort_or_shadowed_adapter_is_rejected_before_spawn() {
    let mut stub = Stub::new();
    let auth = Auth::Legacy(None);
    let shadow = AdapterManifest {
        id: "codex".into(),
        display_name: String::new(),
        executables: vec!["fixture".into()],
        args: vec!["{prompt}".into()],
        stream: StreamDialect::Jsonl,
        model_flag: None,
        resume_flag: None,
        timeout_secs: None,
    };
    stub.effort = Some("high");
    for spec in [
        SpawnSpec::Manifest(shadow),
        SpawnSpec::Builtin(Cursor),
        SpawnSpec::Builtin(Dsh),
        SpawnSpec::Builtin(OpenClaw),
        SpawnSpec::Builtin(Mock),
    ] {
        assert!(stub.run(spec, None, &auth, "", "").await.is_err());
    }
    for level in ["", " high", "HIGH", "high\n--other", "none"] {
        stub.effort = Some(level);
        assert!(stub
            .run(SpawnSpec::Builtin(ClaudeCode), None, &auth, "", "")
            .await
            .is_err());
    }
    stub.effort = Some("low");
    for model in [
        None,
        Some(""),
        Some("default"),
        Some("model"),
        Some("/bad"),
        Some("provider/"),
        Some("provider//model"),
        Some("p/model#old"),
        Some("p/with space"),
        Some("p/m\n"),
        Some("-p/model"),
    ] {
        stub.model = model;
        assert!(
            stub.run(SpawnSpec::Builtin(OpenCode), None, &auth, "", "")
                .await
                .is_err(),
            "{model:?}"
        );
    }
    assert!(!stub.dir.path().join("argv").exists());
}
