//! Saves received files in the person's Downloads folder.

use std::{
    fs::{self, File, OpenOptions},
    io::ErrorKind,
    path::{Path, PathBuf},
};

use finalhope_core::{CoreError, Node};
use tauri::{AppHandle, Manager};

const MAX_COPIES: u32 = 1_000;

fn folder(app: &AppHandle) -> Result<PathBuf, CoreError> {
    // Tests must not touch the real folder. Not present in release builds.
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("FINALHOPE_TEST_DATA") {
        return Ok(path.into());
    }
    app.path()
        .download_dir()
        .map_err(|_| CoreError::FileUnavailable)
}

/// Makes a new file: "name.txt", or "name (2).txt" if that exists.
fn create(folder: &Path, name: &str) -> Result<(PathBuf, File), CoreError> {
    let (stem, ending) = match name.rsplit_once('.') {
        Some((stem, ending)) => (stem, format!(".{ending}")),
        None => (name, String::new()),
    };
    for copy in 1..=MAX_COPIES {
        let path = folder.join(match copy {
            1 => name.to_owned(),
            _ => format!("{stem} ({copy}){ending}"),
        });
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(_) => break,
        }
    }
    Err(CoreError::FileUnavailable)
}

/// Tells Windows that the file came from someone else, so that it warns before
/// it runs a program.
#[cfg(windows)]
fn mark(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    // Disks without this feature can't be marked.
    let _ = fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

#[cfg(not(windows))]
fn mark(_: &Path) {}

pub fn save(app: &AppHandle, node: &Node, id: &str, message: &str) -> Result<String, CoreError> {
    let folder = folder(app)?;
    let mut made = None;
    let result = node.save_file(id, message, |name| {
        let (path, file) = create(&folder, name)?;
        mark(&path);
        made = Some(path);
        Ok(file)
    });
    let path = made.ok_or(CoreError::FileUnavailable);
    if let Err(error) = result {
        if let Ok(path) = path {
            let _ = fs::remove_file(path);
        }
        return Err(error);
    }
    let path = path?;
    let name = path.file_name().unwrap_or_default();
    Ok(name.to_string_lossy().into_owned())
}

/// Saves bytes made on this device, such as a backup, under a new name.
pub fn save_bytes(app: &AppHandle, name: &str, bytes: &[u8]) -> Result<String, CoreError> {
    use std::io::Write;
    let (path, mut file) = create(&folder(app)?, name)?;
    if file.write_all(bytes).and_then(|()| file.sync_all()).is_err() {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(CoreError::NoSpace);
    }
    let name = path.file_name().unwrap_or_default();
    Ok(name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_existing_file_is_never_replaced() {
        let folder = std::env::temp_dir().join(format!("finalhope-save-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let names: Vec<_> = ["a.b.txt", "a.b.txt", "a.b.txt", "plain", "plain"]
            .iter()
            .map(|name| create(&folder, name).unwrap().0)
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(
            names,
            [
                "a.b.txt",
                "a.b (2).txt",
                "a.b (3).txt",
                "plain",
                "plain (2)"
            ]
        );
    }
}
