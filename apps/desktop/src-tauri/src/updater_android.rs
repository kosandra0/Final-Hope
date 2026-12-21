//! Hands a checked APK to Android's own install screen, through `Updater.kt`.

use std::path::{Path, PathBuf};

use jni::objects::{JObject, JString, JValue};

use crate::android::with_class;

/// The app's cache folder for updates, which `Updater.kt` may share with the installer.
pub fn folder() -> Option<PathBuf> {
    with_class("Updater", |env, context, class| {
        let found = env
            .call_static_method(class, "folder", "(Landroid/content/Context;)Ljava/lang/String;", &[JValue::Object(context)])?
            .l()?;
        let text: String = env.get_string(&JString::from(found))?.into();
        Ok(PathBuf::from(text))
    })
    .ok()
}

pub fn install(path: &Path) {
    let _ = with_class("Updater", |env, context, class| {
        let path: JObject = env.new_string(path.to_string_lossy())?.into();
        env.call_static_method(
            class,
            "install",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(context), JValue::Object(&path)],
        )?
        .v()
    });
}
