use super::*;
fn fixture(dir: &Path) -> (PathBuf, PathBuf, PathBuf, Vec<u8>) {
    let file = dir.join("ohMyWorkPanel_2.1.2_x64.AppImage");
    let mount = dir.join("mount");
    let exe = mount.join("usr/bin/ohmyworkpanel");
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    fs::write(&exe, b"mount").unwrap();
    let data = b"\x7fELF\x02\x01\x01\0AI\x02\0\0\0\0\0\x03\0\x3e\0old".to_vec();
    fs::write(&file, &data).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
    }
    (file, mount, exe, data)
}

#[test]
fn only_the_running_panel_can_be_updated() {
    let dir = tempfile::tempdir().unwrap();
    let (file, mount, exe, data) = fixture(dir.path());
    assert_eq!(target(&file, &mount, &exe).unwrap(), file);
    assert!(target(&file, &mount, &file).is_err());
    let other = dir.path().join("editor.AppImage");
    fs::write(&other, &data).unwrap();
    assert!(target(&other, &mount, &exe).is_err());
    for offset in [0, 4, 8, 10, 16, 18] {
        let mut bad = data.clone();
        bad[offset] = 0;
        fs::write(&file, &bad).unwrap();
        assert!(target(&file, &mount, &exe).is_err());
    }
    #[cfg(unix)]
    {
        fs::write(&file, &data).unwrap();
        let alias = dir.path().join("ohMyWorkPanel.AppImage");
        std::os::unix::fs::symlink(&file, &alias).unwrap();
        assert!(target(&alias, &mount, &exe).is_err());
        #[cfg(target_os = "linux")]
        {
            fs::hard_link(&file, dir.path().join("link")).unwrap();
            assert!(target(&file, &mount, &exe).is_err());
        }
    }
}

#[test]
fn reject_modified_package_then_swap_verified_image_and_reopen_db() {
    let dir = tempfile::tempdir().unwrap();
    let (file, _, exe, data) = fixture(dir.path());
    let db = dir.path().join("db.sqlite3");
    crate::db::init_db(&db).unwrap();
    let conn = crate::db::open_db(&db).unwrap();
    crate::release_drain::set_enabled(&conn, true).unwrap();
    let package = dir.path().join("download");
    let mut updated = data.clone();
    updated[20..].copy_from_slice(b"new");
    fs::write(&package, &updated).unwrap();
    let digest = hash(&package).unwrap();
    fs::write(&package, &data).unwrap();
    assert!(swap(&db, &file, &package, &digest).is_err());
    assert_eq!(fs::read(&file).unwrap(), data);
    fs::write(&package, &updated).unwrap();
    swap(&db, &file, &package, &digest).unwrap();
    assert_eq!(fs::read(&file).unwrap(), updated);
    assert_eq!(fs::read(exe).unwrap(), b"mount");
    assert!(crate::release_drain::is_enabled(&crate::db::open_db(&db).unwrap()).unwrap());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(file).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}
