//! Starting with Windows and staying in the notification area (the tray).
#![allow(unsafe_code)]

use std::{fs, path::PathBuf};

use windows_sys::Win32::{
    Foundation::ERROR_SUCCESS,
    System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
        RegQueryValueExW, RegSetValueExW,
    },
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "FINAL-HOPE";
/// Given when Windows starts the app, so it opens in the tray instead of on screen.
pub const HIDDEN: &str = "--hidden";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn open(access: u32) -> Option<HKEY> {
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: both strings end in a zero, and `key` is written only on success.
    let done = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), 0, access, &raw mut key) };
    (done == ERROR_SUCCESS).then_some(key)
}

/// Whether Windows starts the app when the person signs in.
pub fn starts_with_windows() -> bool {
    let Some(key) = open(KEY_QUERY_VALUE) else { return false };
    // SAFETY: only asks whether the value exists; the key is closed afterwards.
    let found = unsafe {
        let found = RegQueryValueExW(
            key,
            wide(NAME).as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        RegCloseKey(key);
        found
    };
    found == ERROR_SUCCESS
}

/// Adds or removes the app from the person's own sign-in list. Nothing system-wide changes.
pub fn set_starts_with_windows(enabled: bool) -> bool {
    let Some(key) = open(KEY_SET_VALUE) else { return false };
    let done = if enabled {
        let Ok(program) = std::env::current_exe() else {
            // SAFETY: the key came from `open`.
            unsafe { RegCloseKey(key) };
            return false;
        };
        let command = wide(&format!("\"{}\" {HIDDEN}", program.display()));
        // SAFETY: `command` is a zero-ended UTF-16 string and its size is given in bytes.
        unsafe {
            RegSetValueExW(
                key,
                wide(NAME).as_ptr(),
                0,
                REG_SZ,
                command.as_ptr().cast(),
                u32::try_from(command.len() * 2).unwrap_or(u32::MAX),
            )
        }
    } else {
        // SAFETY: the name ends in a zero.
        let gone = unsafe { RegDeleteValueW(key, wide(NAME).as_ptr()) };
        if gone == 2 { ERROR_SUCCESS } else { gone } // 2: it was not there.
    };
    // SAFETY: the key came from `open`.
    unsafe { RegCloseKey(key) };
    done == ERROR_SUCCESS
}

fn tray_file(folder: &std::path::Path) -> PathBuf {
    folder.join("stays-in-tray")
}

/// Whether closing the window keeps the app running in the tray.
pub fn stays_in_tray(folder: &std::path::Path) -> bool {
    tray_file(folder).exists()
}

pub fn set_stays_in_tray(folder: &std::path::Path, enabled: bool) -> bool {
    let file = tray_file(folder);
    if enabled {
        fs::write(file, b"yes").is_ok()
    } else {
        fs::remove_file(file).is_ok() || !tray_file(folder).exists()
    }
}
