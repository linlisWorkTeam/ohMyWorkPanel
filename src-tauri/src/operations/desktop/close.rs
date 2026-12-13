use std::{
    fs,
    io::{self, Write},
    path::Path,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Ask,
    Hide,
    ConfirmExit,
}

pub fn decide(saved: Option<&str>, tray_available: bool, explicit_exit: bool) -> Action {
    if explicit_exit {
        return Action::ConfirmExit;
    }
    match saved {
        Some("exit") => Action::ConfirmExit,
        Some("tray") if tray_available => Action::Hide,
        _ => Action::Ask,
    }
}

const NAME: &str = "window-close.txt";

pub(super) fn saved(dir: &Path) -> Option<String> {
    fs::read_to_string(dir.join(NAME)).ok()
}

pub(super) fn save(dir: &Path, action: &Action) -> io::Result<()> {
    let path = dir.join(NAME);
    let value = match action {
        Action::Hide => "tray",
        Action::ConfirmExit => "exit",
        Action::Ask => {
            return match fs::remove_file(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            }
        }
    };
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(value.as_bytes())?;
    temp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preference_is_local_resettable_and_fails_safe() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        assert_eq!(saved(dir), None);
        save(dir, &Action::Hide).unwrap();
        assert_eq!(decide(saved(dir).as_deref(), true, false), Action::Hide);
        save(dir, &Action::ConfirmExit).unwrap();
        assert_eq!(
            decide(saved(dir).as_deref(), false, false),
            Action::ConfirmExit
        );
        fs::write(dir.join(NAME), "exit\n").unwrap();
        assert_eq!(decide(saved(dir).as_deref(), true, false), Action::Ask);
        save(dir, &Action::Ask).unwrap();
        save(dir, &Action::Ask).unwrap();
        assert_eq!(saved(dir), None);
    }

    #[test]
    fn closing_never_hides_without_a_tray_or_bypasses_explicit_exit() {
        let cases: &[(Option<&str>, bool, bool, Action)] = &[
            (None, true, false, Action::Ask),
            (None, false, false, Action::Ask),
            (Some("tray"), true, false, Action::Hide),
            (Some("exit"), true, false, Action::ConfirmExit),
            (Some("tray"), false, false, Action::Ask),
            (Some("exit"), false, false, Action::ConfirmExit),
            (Some("nonsense"), true, false, Action::Ask),
            (Some("Tray"), true, false, Action::Ask),
            (Some(""), true, false, Action::Ask),
            (Some(" tray"), true, false, Action::Ask),
            (None, true, true, Action::ConfirmExit),
            (None, false, true, Action::ConfirmExit),
            (Some("tray"), true, true, Action::ConfirmExit),
            (Some("exit"), false, true, Action::ConfirmExit),
        ];
        for &(saved, tray, exit, ref want) in cases {
            assert_eq!(decide(saved, tray, exit), *want, "{saved:?} {tray} {exit}");
        }
    }
}
