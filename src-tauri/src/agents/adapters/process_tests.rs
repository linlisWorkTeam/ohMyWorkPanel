//! Run this same test binary as a local fixture. No shell, model, or real CLI.
use super::{
    codex,
    manifest::{AdapterManifest, SpawnSpec, StreamDialect},
    run_mock_stream, run_streaming,
};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::time::{sleep, timeout};

const MODE: &str = "workpanel-child-mode";
const READY: &str = "workpanel-fixture-ready";
const LOCK: &str = "workpanel-fixture-live";

fn fixture_args() -> Vec<String> {
    vec![
        "--exact".into(),
        format!(
            "{}::child_fixture",
            module_path!().split_once("::").unwrap().1
        ),
        "--nocapture".into(),
    ]
}

#[test]
fn child_fixture() {
    if !std::env::args().skip(1).eq(fixture_args()) {
        return;
    }
    let Ok(mode) = fs::read_to_string(MODE) else {
        return;
    };
    match mode.as_str() {
        "continuous" => {
            let mut stdout = io::stdout().lock();
            writeln!(stdout, "{READY}").unwrap();
            for _ in 0..1000 {
                if writeln!(stdout, "late").is_err() {
                    break;
                }
            }
        }
        "pipe-owner" => {
            // The launcher exits and closes stdout. Its child still owns stderr.
            fs::write(MODE, "holding").unwrap();
            #[expect(
                clippy::zombie_processes,
                reason = "the fixture must outlive its launcher to exercise inherited stderr after stdout EOF"
            )]
            let _child = Command::new(std::env::current_exe().unwrap())
                .args(fixture_args())
                .stdout(Stdio::null())
                .stderr(Stdio::inherit())
                .spawn()
                .unwrap();
        }
        "holding" => {
            let guard = File::create(LOCK).unwrap();
            guard.lock().unwrap();
            fs::write(READY, "ready").unwrap();
            // Bound the fixture even when exercising a broken implementation.
            std::thread::sleep(Duration::from_secs(4));
        }
        "quiet" => {
            std::thread::sleep(Duration::from_millis(500));
            println!("finished");
        }
        _ => panic!("unrecognized test fixture"),
    }
}

async fn exercise(
    dir: &Path,
    mode: &str,
    limit: Option<u64>,
    token: Arc<AtomicBool>,
) -> Result<Vec<String>, String> {
    fs::write(dir.join(MODE), mode).unwrap();
    let spec = SpawnSpec::Manifest(AdapterManifest {
        id: "fixture".into(),
        display_name: String::new(),
        executables: vec![],
        args: fixture_args(),
        stream: StreamDialect::Plain,
        resume_flag: None,
        model_flag: None,
        timeout_secs: None,
    });
    let mut lines = vec![];
    run_streaming(
        &super::Invocation {
            spec: &spec,
            executable: &std::env::current_exe().unwrap(),
            workspace: dir,
            runner: None,
            model: None,
            effort: None,
            restricted: false,
            timeout_secs: limit,
            auth: &codex::Auth::Legacy(None),
        },
        "",
        None,
        &token,
        |_, text, _| {
            if text.contains(READY) {
                token.store(true, Ordering::SeqCst);
            }
            lines.push(text);
            std::future::ready(Ok(()))
        },
        |_| panic!("a plain manifest cannot provide trusted metadata"),
    )
    .await?;
    Ok(lines)
}

#[tokio::test]
async fn cancellation_precedes_already_buffered_lines() {
    let dir = tempfile::tempdir().unwrap();
    let token = Arc::new(AtomicBool::new(false));
    let lines = exercise(dir.path(), "continuous", None, token.clone())
        .await
        .unwrap();
    assert!(token.load(Ordering::SeqCst));
    assert!(!lines.iter().any(|s| s == "late"));
}

#[cfg(any(target_os = "linux", windows))]
#[tokio::test]
async fn cancellation_reaps_descendant_after_stdout_eof() {
    let dir = tempfile::tempdir().unwrap();
    let token = Arc::new(AtomicBool::new(false));
    let task = exercise(dir.path(), "pipe-owner", None, token.clone());
    let cancel = async {
        while !dir.path().join(READY).exists() {
            sleep(Duration::from_millis(10)).await;
        }
        token.store(true, Ordering::SeqCst);
    };
    let (result, ()) = timeout(Duration::from_secs(3), async { tokio::join!(task, cancel) })
        .await
        .unwrap();
    result.unwrap();
    // Exiting releases the file lock even in a Linux CI container where PID 1
    // does not reap orphaned descendants. A PID existence check would not.
    let guard = File::open(dir.path().join(LOCK)).unwrap();
    timeout(Duration::from_secs(1), async {
        while guard.try_lock().is_err() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn background_deadline_stops_a_quiet_child_while_ordinary_can_finish() {
    let dir = tempfile::tempdir().unwrap();
    let token = Arc::new(AtomicBool::new(false));
    let error = exercise(dir.path(), "quiet", Some(0), token.clone())
        .await
        .unwrap_err();
    assert!(error.contains("超时"));
    let lines = exercise(dir.path(), "quiet", None, token).await.unwrap();
    assert!(lines.iter().any(|s| s.contains("finished")));
}

#[tokio::test]
async fn collected_response_stops_while_the_process_is_silent() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(MODE), "holding").unwrap();
    let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
    command.args(fixture_args()).current_dir(dir.path());
    let token = AtomicBool::new(false);
    let run = super::process::run(&mut command, true, None, &token, super::process::collect);
    let cancel = async {
        while !dir.path().join(READY).exists() {
            sleep(Duration::from_millis(10)).await;
        }
        token.store(true, Ordering::SeqCst);
    };
    let (result, ()) = timeout(Duration::from_secs(3), async { tokio::join!(run, cancel) })
        .await
        .unwrap();
    assert!(result.unwrap().is_none());
    let guard = File::open(dir.path().join(LOCK)).unwrap();
    guard.try_lock().unwrap();
}

#[tokio::test]
async fn mock_stop_during_delta_skips_the_remaining_sleep() {
    let token = Arc::new(AtomicBool::new(false));
    timeout(
        Duration::from_millis(150),
        run_mock_stream(&token, |_, _, _| {
            token.store(true, Ordering::SeqCst);
            std::future::ready(Ok(()))
        }),
    )
    .await
    .unwrap()
    .unwrap();
}
