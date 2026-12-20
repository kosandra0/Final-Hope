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
