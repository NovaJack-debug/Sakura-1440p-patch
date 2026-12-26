//! Startup diagnostics are deliberately independent of the window, audio,
//! Steam import and the game's log settings. Write probes use new temporary
//! files with delete-on-close. Diagnostics never open existing saves for writing.
use anyhow::{ensure, Context, Result};
use std::fs;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

fn append(path: &Path, message: &str) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(
        file,
        "{} [{}] {}",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
        std::process::id(),
        message.replace(['\r', '\n'], " ")
    )
}

pub(crate) fn note(message: &str) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if super::edition_for(&exe).is_none() {
        return;
    }
    let path = exe.with_extension("launch.log");
    if append(&path, message).is_err() {
        let dir = std::env::temp_dir().join("Sakura1440");
        if let Some(name) = path.file_name() {
            if fs::create_dir_all(&dir).is_ok() {
                let _ = append(&dir.join(name), message);
            }
        }
    }
}

// Probe the nearest existing directory if this is a fresh installation.
// CREATE_NEW + FILE_FLAG_DELETE_ON_CLOSE cannot overwrite an existing save.
pub(super) fn writable(path: &Path) -> Result<()> {
    let mut dir = path;
    while !dir.try_exists()? {
        dir = dir.parent().context("找不到存档目录的上级文件夹")?;
    }
    ensure!(dir.is_dir(), "目标位置已经是文件");
    let name = format!(
        ".sakura-check-{}-{}.tmp",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    );
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(0x04000000)
        .open(dir.join(name))?;
    file.write_all(b"check")?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sakura_check_leaves_no_profile_or_probe() {
        let dir = std::env::temp_dir().join(format!("sakura-startup-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        writable(&dir.join("Japanese/save")).unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let log = dir.join("test.log");
        append(&log, "one").unwrap();
        assert!(writable(&log).is_err());
        append(&log, "two").unwrap();
        let lines = fs::read_to_string(&log).unwrap();
        assert_eq!(lines.lines().count(), 2);
        fs::remove_file(log).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn sakura_check_resources_without_cloud_or_game() {
        use super::super::{Edition, SakuraPatch};
        let Some(roots) = std::env::var_os("SAKURA_SCRIPT_ROOTS") else {
            return;
        };
        let tmp = std::env::temp_dir().join(format!("sakura-empty-profile-{}", std::process::id()));
        assert!(!tmp.exists());
        for root in std::env::split_paths(&roots) {
            let len = fs::metadata(root.join("Sakura.hcb")).unwrap().len();
            let mut editions = vec![if len < 5_000_000 {
                Edition::Steam
            } else {
                Edition::Chinese
            }];
            if len == super::super::ORIGINAL_LENGTH as u64 {
                editions.push(Edition::Japanese);
            }
            for edition in editions {
                let (original, revision, compatibility) =
                    SakuraPatch::original_script(&root, edition).unwrap();
                let patch = SakuraPatch {
                    root: root.clone(),
                    data: tmp.clone(),
                    edition,
                    original,
                    revision,
                    compatibility,
                };
                patch.resources(None, true).unwrap();
                assert!(!tmp.exists());
            }
        }
    }
}
