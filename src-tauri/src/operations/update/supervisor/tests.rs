use super::*;

#[test]
fn companion_requires_exact_complete_request_and_newer_version() {
    assert!(!run_companion());
    let stable = env!("CARGO_PKG_VERSION").split('-').next().unwrap();
    let same_core = serde_json::to_vec(&("a".repeat(64), stable)).unwrap();
    assert_eq!(
        read_request(same_core.as_slice()).is_ok(),
        !env!("CARGO_PKG_VERSION_PRE").is_empty()
    );
    let bytes = serde_json::to_vec(&("b".repeat(64), "50000.0.1")).unwrap();
    for i in 0..bytes.len() {
        assert!(read_request(&bytes[..i]).is_err());
    }
    assert_eq!(read_request(bytes.as_slice()).unwrap().1, "50000.0.1");
    for value in ["1.0.0", "50000.0.1-extra", "65536.0.1", "50000.0.1.2"] {
        let bad = serde_json::to_vec(&("b".repeat(64), value)).unwrap();
        assert!(read_request(bad.as_slice()).is_err());
    }
    assert!(read_request(&[b' '; 257][..]).is_err());
}

#[test]
fn restrict_target_hold_staged_bytes_and_only_remove_verified_completed_copy() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join(".panel-stage-example");
    fs::create_dir(&dir).unwrap();
    let exe = dir.join(COMPANION);
    fs::write(&exe, b"synthetic").unwrap();
    assert!(preflight().is_err());
    assert!(same_program(&exe, &exe).is_ok());
    let other = dir.join("unrelated.exe");
    fs::write(&other, b"keep").unwrap();
    assert!(same_program(&exe, &other).is_err());
    assert!(file_version(&exe).is_none());
    let digest = hash(&exe).unwrap();
    assert!(checked_file(&exe, &"b".repeat(64)).is_err());
    let held = checked_file(&exe, &digest).unwrap();
    assert!(fs::write(&exe, b"modified").is_err());
    drop(held);
    cleanup(data.path());
    assert!(exe.is_file());
    fs::write(dir.join("complete"), "x".repeat(64)).unwrap();
    cleanup(data.path());
    assert!(exe.is_file());
    fs::write(dir.join("complete"), digest).unwrap();
    cleanup(data.path());
    assert!(!exe.exists());
    assert_eq!(fs::read(other).unwrap(), b"keep");
}
