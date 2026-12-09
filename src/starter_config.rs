//! The inert first-run configuration, and the check that a running daemon is
//! still using it.
//!
//! The Windows installer used to carry this file as a component, and an
//! upgrade could replace an operator's configuration with it. The installer
//! now asks `protect-config --create-starter-if-missing` to write it, which
//! only ever creates it. A daemon that finds the starter loaded says so, since
//! the starter lends nothing and a replaced configuration is otherwise silent.
use std::path::{Path, PathBuf};

/// The exact text of `packaging/vacancyd.starter.toml`.
pub const STARTER: &str = include_str!("../packaging/vacancyd.starter.toml");

/// Whether `raw` is the unmodified starter. Line endings and surrounding
/// whitespace do not count as modification, so an editor that rewrote the
/// file without changing a setting does not hide it. `setup --replace-starter`
/// applies the same rule before it replaces a file.
pub fn matches_starter(raw: &str) -> bool {
    raw.replace("\r\n", "\n").trim() == STARTER.replace("\r\n", "\n").trim()
}

/// Create the starter at `path` only if nothing exists there. Returns whether
/// it was created. An existing file, link or directory is left alone and is
/// not an error: the exclusive create cannot replace or truncate anything.
/// A write that fails part way removes the half-written file, so a retry
/// starts clean and the service never reads a truncated starter.
#[cfg(any(windows, test))]
pub fn write_if_absent(path: &Path) -> std::io::Result<bool> {
    use std::io::Write;
    let mut file = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(error) => return Err(error),
    };
    if let Err(error) = file
        .write_all(STARTER.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        // Remove only the file this call created; nothing else was touched.
        let _ = std::fs::remove_file(path);
        return Err(error);
    }
    Ok(true)
}

/// A warning for `/status` and the service log when the configuration the
/// daemon loaded (`loaded`, its bytes) is the starter, or `None` when it is
/// not. When a saved earlier configuration sits beside it, the warning names
/// the newest one, because replacement by an upgrade is the case it exists to
/// catch.
pub fn warning_for(config_path: &Path, loaded: &[u8]) -> Option<String> {
    if !std::str::from_utf8(loaded).is_ok_and(matches_starter) {
        return None;
    }
    let mut warning = String::from(
        "the loaded configuration is the unmodified starter, which has no upstreams, so it lends nothing; configure an upstream, check it with the installed vacancyd executable's check-config --config <path> (from an elevated terminal on Windows), then restart vacancyd",
    );
    if let Some(backup) = newest_backup(config_path) {
        warning.push_str(&format!(
            ". Found a backup at {}; confirm it contains your settings before restoring it",
            backup.display()
        ));
    }
    Some(warning)
}

/// The most recently modified saved copy of a configuration beside
/// `config_path`: setup's `vacancyd-before-setup-*.toml`, an operator's
/// `vacancyd.before-*.toml`, or a `vacancyd*.bak`. Reads only the one
/// directory and gives up on an unreadable entry.
fn newest_backup(config_path: &Path) -> Option<PathBuf> {
    // A scan past this many names is not looking at a configuration folder.
    const SCAN_LIMIT: usize = 1000;
    let directory = config_path.parent().filter(|p| !p.as_os_str().is_empty())?;
    std::fs::read_dir(directory)
        .ok()?
        .take(SCAN_LIMIT)
        .filter_map(Result::ok)
        .filter(|entry| entry.path() != config_path && is_backup_name(&entry.file_name()))
        .filter_map(|entry| {
            let meta = entry.metadata().ok().filter(|m| m.is_file())?;
            Some((meta.modified().ok()?, entry.path()))
        })
        .max()
        .map(|(_, path)| path)
}

fn is_backup_name(name: &std::ffi::OsStr) -> bool {
    let Some(name) = name.to_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    let saved_toml = ["vacancyd-before-", "vacancyd.before-"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        && name.ends_with(".toml");
    saved_toml || (name.starts_with("vacancyd") && name.ends_with(".bak"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            let path = crate::secure_file::test_root().join(format!(
                "vacancyd-starter-test-{}",
                crate::setup::nonce().unwrap()
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write_aged(path: &Path, bytes: &[u8], age: Duration) {
        std::fs::write(path, bytes).unwrap();
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - age).unwrap();
    }

    #[test]
    fn matches_the_starter_with_either_line_ending_and_nothing_else() {
        assert!(matches_starter(STARTER));
        assert!(matches_starter(&STARTER.replace('\n', "\r\n")));
        assert!(matches_starter(&format!("{STARTER}\n\n")));
        assert!(!matches_starter(
            &STARTER.replace("127.0.0.1:9811", "127.0.0.1:9812")
        ));
        assert!(!matches_starter(""));
    }

    #[test]
    fn creates_the_starter_when_no_file_exists() {
        let dir = Directory::new();
        let path = dir.0.join("vacancyd.toml");
        assert!(write_if_absent(&path).unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), STARTER.as_bytes());
    }

    #[test]
    fn leaves_an_existing_configuration_untouched() {
        let dir = Directory::new();
        let path = dir.0.join("vacancyd.toml");
        let live = b"# operator configuration\n[server]\nlisten = \"127.0.0.1:9999\"\n";
        std::fs::write(&path, live).unwrap();
        assert!(!write_if_absent(&path).unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), live);
    }

    #[test]
    fn leaves_an_empty_existing_file_untouched() {
        let dir = Directory::new();
        let path = dir.0.join("vacancyd.toml");
        std::fs::write(&path, b"").unwrap();
        assert!(!write_if_absent(&path).unwrap());
        assert!(std::fs::read(&path).unwrap().is_empty());
    }

    #[test]
    fn does_not_warn_about_a_customized_configuration() {
        let dir = Directory::new();
        let path = dir.0.join("vacancyd.toml");
        write_aged(
            &dir.0.join("vacancyd.before-1.toml"),
            b"old",
            Duration::ZERO,
        );
        assert_eq!(
            warning_for(&path, b"[server]\nlisten = \"127.0.0.1:9811\"\n"),
            None
        );
        assert_eq!(warning_for(&path, &[0xff, 0xfe]), None);
    }

    #[test]
    fn warns_that_the_starter_lends_nothing_when_no_backup_exists() {
        let dir = Directory::new();
        let path = dir.0.join("vacancyd.toml");
        std::fs::write(dir.0.join("vacancyd-borrow-ab12.token"), b"secret").unwrap();
        let warning = warning_for(&path, STARTER.as_bytes()).unwrap();
        assert!(warning.contains("unmodified starter"), "{warning}");
        assert!(warning.contains("lends nothing"), "{warning}");
        assert!(!warning.contains("backup"), "{warning}");
        assert!(!warning.contains("token"), "{warning}");
    }

    #[test]
    fn warning_names_the_newest_saved_configuration() {
        let dir = Directory::new();
        let path = dir.0.join("vacancyd.toml");
        write_aged(
            &dir.0.join("vacancyd.before-test-old-20200101.toml"),
            b"older",
            Duration::from_secs(86_400),
        );
        write_aged(
            &dir.0.join("vacancyd-before-setup-0123.toml"),
            b"newer",
            Duration::from_secs(60),
        );
        // Not saved configurations: another extension, another name, a folder.
        write_aged(&dir.0.join("vacancyd.log"), b"log", Duration::ZERO);
        write_aged(&dir.0.join("notes-before-x.toml"), b"x", Duration::ZERO);
        std::fs::create_dir(dir.0.join("vacancyd-before-dir.toml")).unwrap();
        let warning = warning_for(&path, STARTER.replace('\n', "\r\n").as_bytes()).unwrap();
        assert!(
            warning.contains("vacancyd-before-setup-0123.toml"),
            "{warning}"
        );
        assert!(!warning.contains("test-old"), "{warning}");
        assert!(warning.contains("before restoring it"), "{warning}");
    }

    #[test]
    fn warning_recognizes_a_bak_copy() {
        let dir = Directory::new();
        let path = dir.0.join("vacancyd.toml");
        write_aged(&dir.0.join("vacancyd.toml.bak"), b"saved", Duration::ZERO);
        let warning = warning_for(&path, STARTER.as_bytes()).unwrap();
        assert!(warning.contains("vacancyd.toml.bak"), "{warning}");
    }
}
