//! Saves received files in the phone's Downloads, through `Saver.kt`.
#![allow(unsafe_code)]

use std::{
    fs::File,
    os::fd::FromRawFd,
    sync::{Mutex, PoisonError},
};

use finalhope_core::{CoreError, Node};
use jni::objects::{JString, JValue};
use tauri::AppHandle;

use crate::android::with_class;

/// `Saver.kt` handles one file at a time.
static TURN: Mutex<()> = Mutex::new(());

fn create(name: &str) -> Result<File, CoreError> {
    let number = with_class("Saver", |env, context, class| {
        let name = env.new_string(name)?;
        env.call_static_method(
            class,
            "create",
            "(Landroid/content/Context;Ljava/lang/String;)I",
            &[JValue::Object(context), JValue::Object(&name)],
        )?
        .i()
    });
    match number {
        // SAFETY: `Saver.kt` detached this descriptor, so nothing else owns it.
        Ok(number) if number >= 0 => Ok(unsafe { File::from_raw_fd(number) }),
        _ => Err(CoreError::FileUnavailable),
    }
}

/// Returns the name the file got.
fn finish(keep: bool) -> Result<String, CoreError> {
    with_class("Saver", |env, context, class| {
        let name = env
            .call_static_method(
                class,
                "finish",
                "(Landroid/content/Context;Z)Ljava/lang/String;",
                &[JValue::Object(context), JValue::Bool(keep.into())],
            )?
            .l()?;
        Ok(env.get_string(&JString::from(name))?.into())
    })
    .map_err(|_| CoreError::FileUnavailable)
}

pub fn save(_: &AppHandle, node: &Node, id: &str, message: &str) -> Result<String, CoreError> {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let mut made = false;
    let result = node.save_file(id, message, |name| {
        let file = create(name)?;
        made = true;
        Ok(file)
    });
    if let Err(error) = result {
        if made {
            let _ = finish(false);
        }
        return Err(error);
    }
    finish(true)
}

/// Saves bytes made on this device, such as a backup, in Downloads.
pub fn save_bytes(_: &AppHandle, name: &str, bytes: &[u8]) -> Result<String, CoreError> {
    use std::io::Write;
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let mut file = create(name)?;
    if file.write_all(bytes).and_then(|()| file.sync_all()).is_err() {
        drop(file);
        let _ = finish(false);
        return Err(CoreError::NoSpace);
    }
    drop(file);
    finish(true)
}
