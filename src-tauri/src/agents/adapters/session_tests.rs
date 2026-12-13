//! Run a tiny disposable executable with the real CLI argv and pipes.
use super::{
    codex::Auth,
    manifest::{AdapterManifest, SpawnSpec, StreamDialect},
    run_streaming,
    AdapterKind::*,
};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::{atomic::AtomicBool, Arc},
};

mod effort;
mod limits;
mod models;

const ID: &str = "95828f30-6911-428f-a950-7064fb8ca1e7";
const STUB: &str = r#"
use std::{fs, env, process};
fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    fs::write("argv", args.join("\n")).unwrap();
    if args.get(1).map(String::as_str) == Some("resume") {
        if let Ok(error)=fs::read_to_string("resume-error") {
            fs::write("resume-argv",args.join("\n")).unwrap();
            eprint!("{error}");
            process::exit(1);
        }
    }
    let session = args.windows(2).find(|p| p[0] == "--session-id")
        .map(|p| p[1].as_str()).unwrap_or("none");
    print!("{}", fs::read_to_string("stdout").unwrap().replace("{{session}}", session));
    let stderr = fs::read_to_string("stderr").unwrap();
    if !stderr.is_empty() {
        eprint!("{stderr}");
        process::exit(1);
    }
}
"#;

pub(crate) fn fixture_cli(dir: &std::path::Path) -> PathBuf {
    let exe = dir.join(format!("stub{}", std::env::consts::EXE_SUFFIX));
    fs::write(dir.join("stub.rs"), STUB).unwrap();
    assert!(Command::new("rustc")
        .current_dir(dir)
        .args(["--edition", "2021", "stub.rs", "-o"])
        .arg(&exe)
        .status()
        .unwrap()
        .success());
    exe
}

struct Stub {
    dir: tempfile::TempDir,
    exe: PathBuf,
    lines: Vec<String>,
    model: Option<&'static str>,
    effort: Option<&'static str>,
    restricted: bool,
}

impl Stub {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let exe = fixture_cli(dir.path());
        Self {
            dir,
            exe,
            lines: Vec::new(),
            model: Some("new-model"),
            effort: None,
            restricted: false,
        }
    }

    async fn run(
        &mut self,
        spec: SpawnSpec,
        id: Option<&str>,
        auth: &Auth,
        out: &str,
        err: &str,
    ) -> Result<Option<String>, String> {
        self.lines.clear();
        fs::write(self.dir.path().join("stdout"), out).unwrap();
        fs::write(self.dir.path().join("stderr"), err).unwrap();
        run_streaming(
            &super::Invocation {
                spec: &spec,
                executable: &self.exe,
                workspace: self.dir.path(),
                runner: None,
                model: self.model,
                effort: self.effort,
                restricted: self.restricted,
                timeout_secs: Some(10),
                auth,
            },
            "task words",
            id,
            &Arc::new(AtomicBool::new(false)),
            |_, text, _| {
                self.lines.push(text);
                std::future::ready(Ok(()))
            },
            |_| Ok(()),
        )
        .await
    }

    fn args(&self) -> Vec<String> {
        fs::read_to_string(self.dir.path().join("argv"))
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

#[test]
fn declared_capabilities_only_and_exact_codex_positions() {
    for kind in [Codex, ClaudeCode, OpenCode, Cursor, OpenClaw] {
        assert!(SpawnSpec::Builtin(kind).persists_session(), "{kind:?}");
    }
    for kind in [Mock, Dsh] {
        assert!(!SpawnSpec::Builtin(kind).persists_session());
    }
    let original = Codex.build_args("request", None, Some("new-model"));
    let mut expected = original.clone();
    expected.insert(1, "resume".into());
    expected.insert(expected.len() - 1, ID.into());
    assert_eq!(
        Codex.build_args("request", Some(ID), Some("new-model")),
        expected
    );
    let mut manifest = AdapterManifest {
        id: "fixture".into(),
        display_name: String::new(),
        executables: vec!["fixture".into()],
        args: vec!["{prompt}".into()],
        stream: StreamDialect::Jsonl,
        model_flag: None,
        resume_flag: None,
        timeout_secs: None,
    };
    assert!(!SpawnSpec::Manifest(manifest.clone()).persists_session());
    manifest
        .args
        .extend(["--resume".into(), "{session}".into()]);
    let spec = SpawnSpec::Manifest(manifest.clone());
    assert!(spec.persists_session());
    assert_eq!(spec.build_args("hello", None, None), ["hello"]);
    assert_eq!(
        spec.build_args("hello", Some(ID), None),
        ["hello", "--resume", ID]
    );
    manifest.args.truncate(1);
    manifest.resume_flag = Some("--resume".into());
    assert!(SpawnSpec::Manifest(manifest.clone()).persists_session());
    manifest.stream = StreamDialect::Plain;
    assert!(!SpawnSpec::Manifest(manifest.clone()).persists_session());
    manifest.stream = StreamDialect::Jsonl;
    manifest.resume_flag = Some("--last".into());
    assert!(super::manifest::validate_manifest(&manifest).is_err());
    manifest.resume_flag = None;
    for arg in [
        "--continue",
        "--last",
        "--session-id=other",
        "--resume",
        "--session",
    ] {
        manifest.args = vec![arg.into(), "{prompt}".into()];
        assert!(
            super::manifest::validate_manifest(&manifest).is_err(),
            "{arg}"
        );
    }
    manifest.args = vec!["--resume".into(), "{session}".into(), "{prompt}".into()];
    assert!(super::manifest::validate_manifest(&manifest).is_ok());
    let spec = SpawnSpec::Manifest(manifest);
    assert_eq!(
        spec.parse_event(r#"{"type":"session.started","sessionId":"plugin-1"}"#)
            .session_id
            .as_deref(),
        Some("plugin-1")
    );
    assert!(spec
        .parse_event(r#"{"type":"tool","sessionId":"unauthorized"}"#)
        .session_id
        .is_none());
}

#[tokio::test]
async fn native_cli_roundtrip_never_reads_nested_or_cross_provider_ids() {
    let mut stub = Stub::new();
    let native = Auth::Native;
    let ordinary = Auth::Legacy(None);
    let panel = Auth::Panel {
        url: "https://fixture.invalid/v1".into(),
        key: "fixture-secret".into(),
    };
    let codex = r#"{"type":"thread.started","thread_id":"$ID"}
{"type":"item.completed","item":{"type":"agent_message","text":"hello","session_id":"poison"}}"#;
    let claude = r#"{"type":"system","subtype":"init","session_id":"$ID"}
{"type":"result","subtype":"success","result":"hello","session_id":"$ID"}"#;
    for (kind, auth, event, id, flag) in [
        (Codex, &native, codex, ID, "resume"),
        (Codex, &panel, codex, ID, "resume"),
        (ClaudeCode, &ordinary, claude, ID, "--resume"),
        (
            OpenCode,
            &ordinary,
            r#"{"type":"text","sessionID":"$ID","part":{"type":"text","sessionID":"$ID","text":"hello"}}"#,
            "ses_tx1999",
            "--session",
        ),
        (Cursor, &ordinary, claude, "cursor-1", "--resume"),
    ] {
        let emitted = event.replace("$ID", id);
        let first = stub
            .run(SpawnSpec::Builtin(kind), None, auth, &emitted, "")
            .await
            .unwrap();
        assert_eq!(first.as_deref(), Some(id), "{kind:?}");
        assert!(!stub.args().iter().any(|s| s == flag));
        let second = stub
            .run(
                SpawnSpec::Builtin(kind),
                first.as_deref(),
                auth,
                &emitted,
                "",
            )
            .await
            .unwrap();
        assert_eq!(second, first);
        assert_eq!(stub.lines, ["hello"]);
        let args = stub.args();
        for arg in ["task words", "new-model", flag, id] {
            assert_eq!(
                args.iter().filter(|s| **s == arg).count(),
                1,
                "{kind:?}: {arg}"
            );
        }
        if kind == Codex {
            assert_eq!(
                args[..4],
                ["exec", "resume", "--json", "--skip-git-repo-check"]
            );
            assert_eq!(args[args.len() - 2..], [id, "task words"]);
            assert_eq!(
                args.iter().any(|s| s.contains("fixture.invalid")),
                matches!(auth, Auth::Panel { .. })
            );
            assert!(!args.iter().any(|s| s.contains("fixture-secret")));
        } else {
            assert!(args.windows(2).any(|w| w == [flag, id]));
        }
    }
    let claw =
        r#"{"payloads":[{"text":"hello"}],"meta":{"agentMeta":{"sessionId":"{{session}}"}}}"#;
    let first = stub
        .run(SpawnSpec::Builtin(OpenClaw), None, &ordinary, claw, "")
        .await
        .unwrap()
        .unwrap();
    assert!(uuid::Uuid::try_parse(&first).is_ok());
    assert_eq!(stub.args()[..3], ["agent", "--session-id", &first]);
    let second = stub
        .run(
            SpawnSpec::Builtin(OpenClaw),
            Some(&first),
            &ordinary,
            claw,
            "",
        )
        .await
        .unwrap();
    assert_eq!(second.as_ref(), Some(&first));
    let third = stub
        .run(SpawnSpec::Builtin(OpenClaw), None, &ordinary, claw, "")
        .await
        .unwrap();
    assert_ne!(third, second);
}

#[test]
fn session_identity_needs_authoritative_metadata() {
    for (kind, raw) in [
        (
            Cursor,
            r#"{"type":"user","session_id":"$ID","message":"user"}"#,
        ),
        (Cursor, r#"{"type":"tool","output":{"session_id":"$ID"}}"#),
        (
            Cursor,
            r#"{"type":"assistant","message":{"content":[{"type":"text","session_id":"$ID"}]}}"#,
        ),
        (
            ClaudeCode,
            r#"{"type":"system","subtype":"init","session_id":"--last"}"#,
        ),
        (
            ClaudeCode,
            r#"{"type":"system","subtype":"init","session_id":"named-chat"}"#,
        ),
        (
            OpenCode,
            r#"{"type":"text","sessionID":"ses_../not-a-session"}"#,
        ),
        (Cursor, r#"{"type":"system","session_id":"-f"}"#),
        (
            Codex,
            r#"{"type":"system","subtype":"init","session_id":"$ID"}"#,
        ),
        (
            OpenClaw,
            r#"{"payloads":[{"text":"ok","sessionId":"$ID"}]}"#,
        ),
        (Dsh, r#"{"type":"system","session_id":"$ID"}"#),
    ] {
        assert_eq!(
            kind.parse_event(&raw.replace("$ID", ID)).session_id,
            None,
            "{kind:?} {raw}"
        );
    }
}

#[tokio::test]
async fn retry_only_unambiguous_preflight_failure_without_effects_or_session_leaks() {
    let mut stub = Stub::new();
    let auth = Auth::Native;
    let err = format!("Session not found: {ID}");
    let status = stub
        .run(SpawnSpec::Builtin(Codex), Some(ID), &auth, "", &err)
        .await
        .unwrap_err();
    assert_eq!(status, super::INVALID_SESSION);
    assert!(stub.lines.is_empty());
    let structured = format!(r#"{{"type":"error","message":"Session not found: {ID}"}}"#);
    let failure = stub
        .run(SpawnSpec::Builtin(Codex), Some(ID), &auth, &structured, "")
        .await
        .unwrap_err();
    assert_eq!(failure, super::INVALID_SESSION);
    let mixed = format!(
        "{structured}\n{}",
        r#"{"type":"item.started","item":{"type":"command_execution"}}"#
    );
    let failure = stub
        .run(SpawnSpec::Builtin(Codex), Some(ID), &auth, &mixed, "")
        .await
        .unwrap_err();
    assert_ne!(failure, super::INVALID_SESSION);
    for (out, error) in [
        ("", "Permission denied"),
        ("", "Network unavailable"),
        ("", "Session not found: another-chat"),
        ("", &format!("{err}\npermission denied")),
        (
            r#"{"type":"item.started","item":{"type":"command_execution"}}"#,
            &err,
        ),
        (r#"{"type":"unknown"}"#, &err),
        (
            r#"{"type":"item.completed","item":{"type":"agent_message","text":"done"}}"#,
            &err,
        ),
        (&structured, "permission denied"),
        (
            &format!(r#"{{"type":"error","message":"Access denied: {ID}"}}"#),
            &err,
        ),
    ] {
        let failure = stub
            .run(SpawnSpec::Builtin(Codex), Some(ID), &auth, out, error)
            .await
            .unwrap_err();
        assert_ne!(failure, super::INVALID_SESSION);
        assert!(!failure.contains(ID));
        assert!(stub.lines.iter().all(|text| !text.contains(ID)));
    }
    let out = format!(r#"{{"type":"thread.started","thread_id":"{ID}"}}"#);
    let wrong_id = "092c777f-d3ae-420a-ba47-526ea993b7aa";
    let failure = stub
        .run(SpawnSpec::Builtin(Codex), Some(wrong_id), &auth, &out, "")
        .await
        .unwrap_err();
    assert_ne!(failure, super::INVALID_SESSION);
    assert!(!failure.contains(ID) && !failure.contains(wrong_id));
    let error = stub
        .run(SpawnSpec::Builtin(Codex), None, &auth, &out, &err)
        .await
        .unwrap_err();
    assert!(!error.contains(ID));
    assert_ne!(error, super::INVALID_SESSION);
}
