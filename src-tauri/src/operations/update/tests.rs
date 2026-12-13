use super::*;
use serde_json::json;

const NAME: &str = "ohMyWorkPanel_2.1.3_x64-setup.exe";
fn github() -> Value {
    json!({"tag_name":"v2.1.3","draft":false,"prerelease":false,"body":"changes",
    "assets":[{"name":"SHA256SUMS.txt"},{"name":NAME,"size":221826376,"state":"uploaded",
    "browser_download_url":format!("{RELEASES}/v2.1.3/{NAME}"),"digest":format!("sha256:{}","A".repeat(64))}]})
}
fn windows(root: &Value) -> AppResult<Release> {
    parse(
        root.to_string().as_bytes(),
        None,
        Platform::Windows,
        "2.1.2",
    )
}

#[test]
fn official_release_uses_only_the_matching_uploaded_asset() {
    let root = github();
    let r = windows(&root).unwrap();
    assert_eq!(r.version, "2.1.3");
    assert_eq!(r.notes.as_deref(), Some("changes"));
    assert_eq!(r.url.unwrap(), format!("{RELEASES}/v2.1.3/{NAME}"));
    assert_eq!(r.digest.unwrap(), "a".repeat(64));
    assert!(parse(root.to_string().as_bytes(), None, Platform::Linux, "2.1.2").is_err());
    for current in ["2.1.3", "3.0.0"] {
        let r = parse(
            root.to_string().as_bytes(),
            None,
            Platform::Windows,
            current,
        )
        .unwrap();
        assert!(r.url.is_none() && r.digest.is_none());
    }
}

#[test]
fn reject_ambiguous_and_invalid_release() {
    let mut root = github();
    root["assets"][0] = root["assets"][1].clone();
    assert!(windows(&root).is_err());
    for flag in ["draft", "prerelease"] {
        let mut root = github();
        root[flag] = json!(true);
        assert!(windows(&root).is_err());
    }
    for v in ["2", "v3.0.0-preview", "2.2.1/other", "3.0.0.4"] {
        let mut root = github();
        root["tag_name"] = json!(v);
        assert!(windows(&root).is_err());
    }
    for (key, value) in [
        ("state", json!("new")),
        ("digest", json!("sha256:bad")),
        ("digest", Value::Null),
        ("size", json!(0)),
        ("size", json!(1_073_741_825_u64)),
        (
            "browser_download_url",
            json!("https://example.invalid/package.exe"),
        ),
    ] {
        let mut root = github();
        root["assets"][1][key] = value;
        assert!(windows(&root).is_err());
    }
}

#[test]
fn custom_manifest_requires_a_hash_and_the_right_platform() {
    let mut root =
        json!({"version":"2.1.3","url":"https://example.org/setup.exe","sha256":"F".repeat(64)});
    let check = |root: &Value| {
        parse(
            root.to_string().as_bytes(),
            Some("https://example.org/update.json"),
            Platform::Windows,
            "2.1.2",
        )
    };
    assert_eq!(check(&root).unwrap().digest.unwrap(), "f".repeat(64));
    for url in [
        "http://example.org/a.exe",
        "https://example.org/a.AppImage",
        "file:///other.exe",
        "https://alice:private@example.org/a.exe",
    ] {
        root["url"] = json!(url);
        assert!(check(&root).is_err());
    }
    root["url"] = json!("https://example.org/setup.exe");
    root["sha256"] = Value::Null;
    assert!(check(&root).is_err());
    assert!(parse(&vec![b' '; LIMIT + 1], None, Platform::Windows, "2.1.2").is_err());
}

#[tokio::test]
async fn explicit_local_checks_never_download_the_installer() {
    let release = json!({"version":"3.0.0","notes":"update","url":"https://example.org/setup.exe","sha256":"f".repeat(64)});
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), release.to_string()).unwrap();
    let url = Url::from_file_path(file.path()).unwrap();
    let result = check(Some(url.as_str()), "3.0.0").await.unwrap();
    assert!(result.url.is_none());
    assert_eq!(result.notes.as_deref(), Some("update"));
    for bad in [
        "http://example.org/update.json",
        "file://other/share/test",
        "--bad",
        "https://me:private@example.org/",
    ] {
        assert!(check(Some(bad), "2.1.2").await.is_err());
    }
}

#[test]
fn linux_never_uses_the_windows_installer() {
    let mut root = github();
    let name = "ohMyWorkPanel_2.1.3_x64.AppImage";
    root["assets"][1]["name"] = json!(name);
    root["assets"][1]["browser_download_url"] = json!(format!("{RELEASES}/v2.1.3/{name}"));
    assert!(windows(&root).is_err());
    let r = parse(root.to_string().as_bytes(), None, Platform::Linux, "2.1.2").unwrap();
    assert!(r.url.unwrap().ends_with(".AppImage"));
}

#[test]
fn a_local_http_manifest_only_allows_its_own_loopback_origin() {
    let check = |url: &str| {
        let root = json!({"version":"2.1.3","url":url,"sha256":"f".repeat(64)});
        parse(
            root.to_string().as_bytes(),
            Some("http://127.0.0.1:8082/update.json"),
            Platform::Windows,
            "2.1.2",
        )
    };
    assert!(check("http://127.0.0.1:8082/setup.exe").is_ok());
    assert!(check("http://127.0.0.1:8083/setup.exe").is_err());
}
