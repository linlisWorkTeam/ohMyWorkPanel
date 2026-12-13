//! Manual opt-in only. A modified or unrelated entry is never replaced.
use std::io;

fn owned(actual: Option<&str>, expected: &str) -> io::Result<bool> {
    match actual {
        None => Ok(false),
        Some(value) if value == expected => Ok(true),
        _ => Err(io::Error::other("已有不同的自启设置，请先在系统中检查")),
    }
}

#[cfg(any(test, windows))]
fn command(path: &str) -> io::Result<String> {
    if path.contains(['"', '\n', '\r', '\0']) || path.is_empty() {
        return Err(io::Error::other("自启路径无效"));
    }
    let value = format!("\"{path}\"");
    if value.encode_utf16().count() > 259 {
        return Err(io::Error::other("登录项路径太长"));
    }
    Ok(value)
}

#[cfg(all(feature = "gui", windows))]
pub(super) fn configure(change: Option<bool>) -> io::Result<bool> {
    use winreg::{enums::*, RegKey};
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "ohMyWorkPanel";
    let exe = std::env::current_exe()?;
    let expected = command(
        exe.to_str()
            .ok_or_else(|| io::Error::other("自启路径无效"))?,
    )?;
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let key = match root.open_subkey_with_flags(KEY, KEY_QUERY_VALUE) {
        Ok(k) => Some(k),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let existing = match key.map(|k| k.get_value::<String, _>(NAME)).transpose() {
        Ok(v) => v,
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let current = owned(existing.as_deref(), &expected)?;
    let Some(enable) = change.filter(|x| *x != current) else {
        return Ok(current);
    };
    if enable {
        root.create_subkey_with_flags(KEY, KEY_SET_VALUE)?
            .0
            .set_value(NAME, &expected)?;
    } else {
        root.open_subkey_with_flags(KEY, KEY_SET_VALUE)?
            .delete_value(NAME)?;
    }
    Ok(enable)
}

#[cfg(any(test, target_os = "linux"))]
mod xdg {
    use super::*;
    use std::{fs, io::Write, path::Path};

    fn entry(exe: &str) -> io::Result<String> {
        if !exe.starts_with('/') || exe.chars().any(char::is_control) {
            return Err(io::Error::other("自启路径无效"));
        }
        // Exec quoting is decoded after the Desktop Entry string escapes.
        let mut quoted = String::new();
        for c in exe.chars() {
            match c {
                '\\' => quoted.push_str("\\\\\\\\"),
                '"' | '$' | '\x60' => {
                    quoted.push_str("\\\\");
                    quoted.push(c);
                }
                '%' => quoted.push_str("%%"),
                _ => quoted.push(c),
            }
        }
        Ok(format!(
            "[Desktop Entry]\nType=Application\nName=ohMyWorkPanel\nExec=\"{quoted}\"\n"
        ))
    }

    pub(super) fn apply(dir: &Path, exe: &str, change: Option<bool>) -> io::Result<bool> {
        let expected = entry(exe)?;
        let path = dir.join("ohmyworkpanel.desktop");
        let existing = match fs::read_to_string(&path) {
            Ok(v) => Some(v),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        let current = owned(existing.as_deref(), &expected)?;
        let Some(enable) = change.filter(|x| *x != current) else {
            return Ok(current);
        };
        if enable {
            fs::create_dir_all(dir)?;
            let mut temp = tempfile::NamedTempFile::new_in(dir)?;
            temp.write_all(expected.as_bytes())?;
            temp.persist_noclobber(path)?;
        } else {
            fs::remove_file(path)?;
        }
        Ok(enable)
    }
}

#[cfg(all(feature = "gui", target_os = "linux"))]
pub(super) fn configure(change: Option<bool>) -> io::Result<bool> {
    use std::{env, path::PathBuf};
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })
        .ok_or_else(|| io::Error::other("无法定位自启目录"))?;
    let exe = match env::var_os("APPIMAGE") {
        Some(path) => PathBuf::from(path).canonicalize()?,
        None => env::current_exe()?,
    };
    xdg::apply(
        &config.join("autostart"),
        exe.to_str()
            .ok_or_else(|| io::Error::other("自启路径无效"))?,
        change,
    )
}

#[cfg(all(feature = "gui", not(any(windows, target_os = "linux"))))]
pub(super) fn configure(_: Option<bool>) -> io::Result<bool> {
    Err(io::Error::other("当前系统不支持登录自启"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_quotes_the_executable_and_never_adopts_custom_values() {
        let value = command(r"C:\Work Panel\panel.exe").unwrap();
        assert_eq!(value, r#""C:\Work Panel\panel.exe""#);
        assert!(!owned(None, &value).unwrap());
        assert!(owned(Some(&value), &value).unwrap());
        assert!(owned(Some("other"), &value).is_err());
        assert!(command("invalid\"path").is_err());
        assert!(command(&"x".repeat(260)).is_err());
    }

    #[test]
    fn linux_login_is_opt_in_idempotent_and_preserves_foreign_entries() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("autostart");
        let path = dir.join("ohmyworkpanel.desktop");
        let set = |value| xdg::apply(&dir, "/opt/Work Panel/100% $test.app", value);
        assert!(!set(None).unwrap());
        assert!(!dir.exists());
        assert!(set(Some(true)).unwrap());
        assert!(set(Some(true)).unwrap());
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains(r#"Exec="/opt/Work Panel/100%% \\$test.app""#));
        assert!(set(None).unwrap());
        assert!(!set(Some(false)).unwrap());
        assert!(!path.exists());
        std::fs::write(&path, "custom").unwrap();
        assert!(set(Some(true)).is_err());
        assert!(set(Some(false)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "custom");
        assert!(xdg::apply(&dir, "/opt/test\nKey=bad", Some(true)).is_err());
    }
}
