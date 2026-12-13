//! Tests call only a temporary executable. Never use the developer's PATH or CLI.
use super::{query, resolve, Executable};
use std::{fs, path::PathBuf, time::Duration};

const STUB: &str = r##"
use std::{env,fs,io::{self,BufRead,Write}};
fn main(){
    let home = env::current_exe().unwrap().parent().unwrap().to_owned();
    let mode = fs::read_to_string(home.join("case")).unwrap();
    let args=env::args().skip(1).collect::<Vec<_>>().join(" ");
    assert_ne!(env::current_dir().unwrap(),home);
    assert_eq!(fs::canonicalize(env::var_os("PATH").unwrap()).unwrap(),fs::canonicalize(&home).unwrap());
    assert_eq!(fs::read_dir(".").unwrap().count(),0);
    eprintln!("stderr/model\nstderr-secret - Never read this");
    match mode.as_str() {
        "timeout" => std::thread::sleep(std::time::Duration::from_secs(30)),
        "too-long" => print!("ok/item\n{}", "X".repeat(1_048_576)),
        "huge" => for n in 0..800 { println!("vendor/model-{n}"); },
        "exit" => { println!("vendor/unconfirmed"); std::process::exit(9); },
        "broken" => println!("not-json"),
        _ => match args.as_str(){
            "--list-models" => println!("Available models\nfoo - Name\nfoo - Name\nsk-abc123 - key\n--bad - bad\nbar — Sample\nTip: hidden"),
            "models" => println!("vendor/model:v1\nvendor/model:v1\nvendor/family/name\nvendor/sk-abc123\nmodel\nhttps://host/path\n../path\nMessage with a / in it"),
            "models list --json" => println!(r#"{{"models":[{{"key":"vendor/item","name":"private label"}},{{"key":"vendor/missing","available":false}},{{"key":"vendor/item"}},{{"key":"--option"}}],"apiKey":"private"}}"#),
            "app-server" => {
                let read=||io::stdin().lock().lines().next().unwrap().unwrap();
                let init=read(); assert!(init.contains(r#""method":"initialize""#)&&init.contains("clientInfo"));
                println!(r#"{{"id":1,"result":{{"userAgent":"stub"}}}}"#);
                io::stdout().flush().unwrap();
                assert!(read().contains(r#""method":"initialized""#));
                let list=read();
                assert!(list.contains(r#""method":"model/list""#));
                assert!(!list.contains("thread") && !list.contains("turn"));
                if mode=="wrong-id" {
                    println!(r#"{{"id":42,"result":{{"data":[{{"id":"foreign"}}]}}}}"#);
                    return;
                }
                if mode=="error" {
                    println!(r#"{{"id":2,"error":{{"message":"private failure"}}}}"#);
                    return;
                }
                println!(r#"{{"method":"warning","params":{{"message":"internal"}}}}"#);
                println!(r#"{{"id":2,"result":{{"data":[{{"id":"picker","model":"o5-current","displayName":"private"}},{{"id":"hide","hidden":true}}],"nextCursor":"p2"}}}}"#);
                io::stdout().flush().unwrap();
                let next=read();
                assert!(next.contains(r#""method":"model/list""#)&&next.contains(r#""cursor":"p2""#));
                println!(r#"{{"id":3,"result":{{"data":[{{"id":"compat"}}],"nextCursor":null}}}}"#);
                io::stdout().flush().unwrap();
                assert!(io::stdin().lock().lines().next().is_none());
            },
            _=>panic!(),
        }
    }
}
"##;

fn fixture() -> (tempfile::TempDir, Executable) {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir
        .path()
        .join(format!("stub{}", std::env::consts::EXE_SUFFIX));
    fs::write(dir.path().join("stub.rs"), STUB).unwrap();
    assert!(std::process::Command::new("rustc")
        .current_dir(dir.path())
        .args(["--edition", "2021", "stub.rs", "-o"])
        .arg(&exe)
        .status()
        .unwrap()
        .success());
    fs::write(dir.path().join("case"), "ok").unwrap();
    let search = dir.path().as_os_str().to_owned();
    (
        dir,
        Executable {
            program: exe,
            search,
        },
    )
}

#[tokio::test]
async fn catalogs_use_only_expected_commands_and_public_model_ids() {
    let (_dir, exe) = fixture();
    for (name, expected) in [
        ("cursor", vec!["foo", "bar"]),
        ("opencode", vec!["vendor/model:v1", "vendor/family/name"]),
        ("openclaw", vec!["vendor/item"]),
        ("codex", vec!["o5-current", "compat"]),
        ("claude-code", vec![]),
        ("mock", vec![]),
    ] {
        assert_eq!(
            query(name, &exe, Duration::from_secs(3)).await,
            expected,
            "{name}"
        );
    }
}

#[tokio::test]
async fn deadline_and_bad_output_drop_everything_without_diagnostics() {
    let (dir, exe) = fixture();
    for (name, mode) in [
        ("opencode", "too-long"),
        ("opencode", "exit"),
        ("openclaw", "broken"),
        ("codex", "wrong-id"),
        ("codex", "error"),
    ] {
        fs::write(dir.path().join("case"), mode).unwrap();
        assert!(
            query(name, &exe, Duration::from_secs(3)).await.is_empty(),
            "{mode}"
        );
    }
    fs::write(dir.path().join("case"), "timeout").unwrap();
    let res = tokio::time::timeout(
        Duration::from_secs(3),
        query("codex", &exe, Duration::from_millis(80)),
    )
    .await
    .unwrap();
    assert!(res.is_empty());
    fs::write(dir.path().join("case"), "huge").unwrap();
    assert_eq!(
        query("opencode", &exe, Duration::from_secs(3)).await.len(),
        500
    );
}

#[test]
fn resolution_never_picks_a_workspace_or_shell_wrapper() {
    let base = tempfile::tempdir().unwrap();
    let package = base.path().join("bin");
    let cwd = base.path().join("project");
    let tools = cwd.join("tools");
    let name = format!("agent{}", std::env::consts::EXE_SUFFIX);
    for dir in [&package, &tools] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("agent.cmd"), "").unwrap();
    }
    let create = |dir: &std::path::Path| {
        let path = dir.join(&name);
        fs::write(&path, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
    };
    create(&tools);
    let paths = [PathBuf::from("."), tools.clone(), package.clone()];
    let trusted = std::slice::from_ref(&package);
    assert_eq!(resolve(&["agent"], &paths, trusted, &cwd), None);
    create(&package);
    assert_eq!(
        resolve(&["agent"], &paths, trusted, &cwd),
        Some(Executable {
            program: package.join(&name).canonicalize().unwrap(),
            search: package.canonicalize().unwrap().into_os_string()
        })
    );
    assert_eq!(resolve(&["agent"], &paths, trusted, &package), None);
    assert_eq!(resolve(&["agent"], &paths, &[tools], &cwd), None);
}
