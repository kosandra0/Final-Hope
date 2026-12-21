//! Background use and notifications on Android, through `Background.kt`.

use std::sync::{Mutex, PoisonError};

use finalhope_core::{BluetoothState, InternetState, LanState, Snapshot};
use jni::objects::JValue;

use crate::android::with_class;

/// What Android was last told, so that it is not asked again for nothing.
static RUNNING: Mutex<bool> = Mutex::new(false);

/// There is nothing to wait for while every connection is off.
pub fn follow(snapshot: &Snapshot) {
    let connected = snapshot.lan != LanState::Off
        || snapshot.bluetooth != BluetoothState::Off
        || snapshot.internet != InternetState::Off;
    let wanted = snapshot.background && connected;
    let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    if *running == wanted {
        return;
    }
    *running = wanted;
    let _ = with_class("Background", |env, context, class| {
        env.call_static_method(
            class,
            "setRunning",
            "(Landroid/content/Context;Z)V",
            &[JValue::Object(context), JValue::Bool(wanted.into())],
        )?
        .v()
    });
}

pub fn is_running() -> bool {
    *RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn arrived(alert: bool) {
    let _ = with_class("Background", |env, context, class| {
        env.call_static_method(
            class,
            "arrived",
            "(Landroid/content/Context;Z)V",
            &[JValue::Object(context), JValue::Bool(alert.into())],
        )?
        .v()
    });
}

fn ask_bool(method: &str) -> Option<bool> {
    with_class("Background", |env, context, class| {
        env.call_static_method(class, method, "(Landroid/content/Context;)Z", &[JValue::Object(context)])?
            .z()
    })
    .ok()
}

/// Whether Android shows the app's notifications.
pub fn notifications_allowed() -> Option<bool> {
    ask_bool("notificationsAllowed")
}

/// Whether battery saving leaves the app alone.
pub fn unrestricted() -> Option<bool> {
    ask_bool("unrestricted")
}

/// 0 opens the notification settings, 1 asks about battery limits.
pub fn open_settings(which: i32) {
    let _ = with_class("Background", |env, context, class| {
        env.call_static_method(
            class,
            "openSettings",
            "(Landroid/content/Context;I)V",
            &[JValue::Object(context), JValue::Int(which)],
        )?
        .v()
    });
}

/// A system notification that a newer version is ready.
pub fn update_ready(version: &str) {
    let _ = with_class("Background", |env, context, class| {
        let version: jni::objects::JObject = env.new_string(version)?.into();
        env.call_static_method(
            class,
            "updateReady",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(context), JValue::Object(&version)],
        )?
        .v()
    });
}

pub fn share(text: &str) {
    let _ = with_class("Background", |env, context, class| {
        let text: jni::objects::JObject = env.new_string(text)?.into();
        env.call_static_method(
            class,
            "share",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(context), JValue::Object(&text)],
        )?
        .v()
    });
}
