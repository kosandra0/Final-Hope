//! Asks Android for the position once, through `Locator.kt`.

use std::{thread, time::Duration};

use finalhope_core::SharedPlace;
use jni::objects::{JString, JValue};

use crate::{Code, android::with_class};

const ASK_EVERY: Duration = Duration::from_millis(300);

fn call(method: &str) -> Result<String, Code> {
    with_class("Locator", |env, context, class| {
        let answer = env
            .call_static_method(
                class,
                method,
                "(Landroid/content/Context;)Ljava/lang/String;",
                &[JValue::Object(context)],
            )?
            .l()?;
        Ok(env.get_string(&JString::from(answer))?.into())
    })
    .map_err(|_| "place_unavailable")
}

/// Waits for a position. `Locator.kt` ends the search after a fixed time, so
/// this ends too.
pub fn find() -> Result<SharedPlace, Code> {
    call("start")?;
    loop {
        let answer = call("state")?;
        match answer.as_str() {
            "searching" => thread::sleep(ASK_EVERY),
            "denied" => return Err("place_denied"),
            "off" => return Err("place_off"),
            found => return parse(found).ok_or("place_not_found"),
        }
    }
}

/// "latitude longitude accuracy time"
fn parse(text: &str) -> Option<SharedPlace> {
    let mut parts = text.split(' ');
    Some(SharedPlace {
        latitude: parts.next()?.parse().ok()?,
        longitude: parts.next()?.parse().ok()?,
        accuracy_m: Some(parts.next()?.parse().ok()?),
        taken_at_ms: parts.next()?.parse().ok()?,
        live_session: None,
        live_until_ms: None,
        live_first: false,
    })
}
