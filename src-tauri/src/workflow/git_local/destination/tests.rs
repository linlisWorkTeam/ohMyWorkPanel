use super::*;
use serde_json::{json, Value};
use std::{fs, path::PathBuf};
use tempfile::TempDir;

fn fixture() -> (TempDir, PathBuf, Group, Value) {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    fs::create_dir(&repo).unwrap();
    let file = dir.path().join("targets.json");
    let group: Group = serde_json::from_value(
        json!({"id":"ci","createdAt":1,"workspacePath":repo,"name":"CI","ownerMemberId":"owner"}),
    )
    .unwrap();
    let record = json!({"groupId":"ci","workspacePath":repo,"url":"https://git.example.invalid:9443/team/repo.git"});
    (dir, file, group, record)
}
fn save(file: &Path, value: Value) {
    fs::write(file, value.to_string()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(file, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

#[test]
fn targets_are_bound_to_one_project_mode_workspace_and_registration() {
    let (_dir, file, mut group, record) = fixture();
    save(&file, json!([record]));
    let target = entry(&file, &group, false).unwrap().0;
    assert_eq!(target.url, record["url"]);
    assert_eq!(target.header(&file, &group, false).unwrap(), None);
    assert!(entry(&file, &group, true).is_err());
    group.id = "other".into();
    assert!(entry(&file, &group, false).is_err());
    group.id = "ci".into();
    group.workspace_path.push_str("/other");
    assert!(entry(&file, &group, false).is_err());
    group
        .workspace_path
        .truncate(group.workspace_path.len() - 6);
    save(&file, json!([record, record]));
    assert!(entry(&file, &group, false).is_err());
    let inside = Path::new(&group.workspace_path).join("targets.json");
    save(&inside, json!([record]));
    assert!(entry(&inside, &group, false).is_err());
    let mut changed = record.clone();
    changed["url"] = json!("https://git.example.invalid/team/changed.git");
    save(&file, json!([changed]));
    assert!(target.header(&file, &group, false).is_err());
    changed["web"] = json!(true);
    save(&file, json!([changed]));
    assert!(entry(&file, &group, true).is_ok());
}

#[test]
fn secrets_are_only_opened_at_execution_and_never_serialized() {
    let (dir, file, group, mut record) = fixture();
    record["credentialFile"] = json!("push.auth.json");
    save(&file, json!([record]));
    let target = entry(&file, &group, false).unwrap().0;
    assert!(!serde_json::to_string(&target)
        .unwrap()
        .contains("auth.json"));
    assert!(target.header(&file, &group, false).is_err());
    let cred = dir.path().join("push.auth.json");
    save(&cred, json!({"username":"alice","token":"sample"}));
    assert_eq!(
        target.header(&file, &group, false).unwrap().as_deref(),
        Some("Authorization: Basic YWxpY2U6c2FtcGxl")
    );
    let linked = dir.path().join("copy.json");
    fs::hard_link(&cred, &linked).unwrap();
    assert!(target.header(&file, &group, false).is_err());
    fs::remove_file(&linked).unwrap();
    save(&cred, json!({"username":"alice:other","token":"sample"}));
    assert!(!target
        .header(&file, &group, false)
        .unwrap_err()
        .contains("sample"));
    record["credentialFile"] = Value::Null;
    save(&file, json!([record]));
    assert!(target.header(&file, &group, false).is_err());
}

#[test]
fn only_unambiguous_https_repository_paths_and_simple_filenames() {
    let (_dir, file, group, mut record) = fixture();
    for url in [
        "http://example.invalid/team/repo",
        "file:///repo",
        "https://a:b@example.invalid/a",
        "https://example.invalid/a?token=sample",
        "https://example.invalid/a#ref",
        "https://example.invalid/a\\b",
        "https://example.invalid/a\nb",
        "https://example.invalid/a/../b",
        "https://example.invalid/./dir",
        "https://example.invalid/%2f",
        "https://example.invalid/",
        "https://example.invalid:0/repo",
        "https://example.invalid:99999/r",
        "https://*.example.invalid/repo",
        "https://example.invalid//repo",
        "https://example.invalid/repo.git/",
    ] {
        record["url"] = json!(url);
        save(&file, json!([record]));
        assert!(entry(&file, &group, false).is_err(), "{url}");
    }
    record["url"] = json!("https://git.example.invalid/team/repo");
    for name in [
        "../token",
        "/tmp/a",
        r"foo\bar",
        "secret:ads",
        "..",
        "",
        "CON",
        "aux.json",
        "name.",
    ] {
        record["credentialFile"] = json!(name);
        save(&file, json!([record]));
        assert!(entry(&file, &group, false).is_err(), "{name}");
    }
    fs::write(&file, vec![b' '; 131073]).unwrap();
    assert!(entry(&file, &group, false).is_err());
}

#[cfg(unix)]
#[test]
fn reject_writable_registry_shared_credentials_and_links() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let (dir, file, group, mut record) = fixture();
    record["credentialFile"] = json!("push.json");
    save(&file, json!([record]));
    let target = entry(&file, &group, false).unwrap().0;
    let cred = dir.path().join("push.json");
    save(&cred, json!({"username":"alice","token":"sample"}));
    fs::set_permissions(&cred, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(target.header(&file, &group, false).is_err());
    let link = dir.path().join("other.json");
    symlink(&file, &link).unwrap();
    assert!(entry(&link, &group, false).is_err());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).unwrap();
    assert!(entry(&file, &group, false).is_err());
}
