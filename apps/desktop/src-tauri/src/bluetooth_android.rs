//! Connects `Bluetooth.kt`, the phone's side of a Bluetooth link, to the core.
// Exported functions need `unsafe(no_mangle)`, so that Android finds them.
#![allow(unsafe_code)]

use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use finalhope_ble::{
    Chunks, Feeder, INSTANCE_BYTES, OnStream, Problem, Radio, Running, Stream, pipe,
};
use jni::{
    JNIEnv,
    errors::Result as JniResult,
    objects::{JByteArray, JClass, JValue},
    sys::{JNI_FALSE, jboolean, jint},
};

use crate::android::with_class;

const HANDSHAKE_LIMIT: Duration = Duration::from_secs(20);

/// Android has one Bluetooth service per app, so this is shared too.
static LINKS: Mutex<Option<Links>> = Mutex::new(None);

struct Links {
    on_stream: OnStream,
    feeders: HashMap<jint, Arc<Feeder>>,
}

fn links() -> MutexGuard<'static, Option<Links>> {
    LINKS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Peripheral;

struct Advertising;

impl Radio for Peripheral {
    fn start(&self, on_stream: OnStream) -> Result<Arc<dyn Running>, Problem> {
        let mut instance = [0; INSTANCE_BYTES];
        getrandom::fill(&mut instance).map_err(|_| Problem::Failed)?;
        *links() = Some(Links {
            on_stream,
            feeders: HashMap::new(),
        });
        // From here on, dropping it cleans up whatever was started.
        let advertising = Arc::new(Advertising);
        let code = with_class("Bluetooth", |env, context, class| {
            let instance = env.byte_array_from_slice(&instance)?;
            env.call_static_method(
                class,
                "start",
                "(Landroid/content/Context;[B)I",
                &[JValue::Object(context), JValue::Object(&instance)],
            )?
            .i()
        });
        match problem(code) {
            None => Ok(advertising),
            Some(problem) => Err(problem),
        }
    }
}

impl Running for Advertising {
    fn problem(&self) -> Option<Problem> {
        problem(with_class("Bluetooth", |env, _, class| {
            env.call_static_method(class, "problem", "()I", &[])?.i()
        }))
    }
}

impl Drop for Advertising {
    fn drop(&mut self) {
        let _ = with_class("Bluetooth", |env, _, class| {
            env.call_static_method(class, "stop", "()V", &[])?.v()
        });
        *links() = None;
    }
}

fn problem(code: JniResult<jint>) -> Option<Problem> {
    match code {
        Ok(0) => None,
        Ok(1) => Some(Problem::Unsupported),
        Ok(2) => Some(Problem::TurnedOff),
        Ok(3) => Some(Problem::NotAllowed),
        _ => Some(Problem::Failed),
    }
}

fn chunk_size(id: jint) -> JniResult<usize> {
    let size = with_class("Bluetooth", |env, _, class| {
        env.call_static_method(class, "chunkSize", "(I)I", &[JValue::Int(id)])?
            .i()
    })?;
    Ok(usize::try_from(size).unwrap_or(1))
}

fn send(id: jint, chunk: &[u8]) -> io::Result<()> {
    let sent = with_class("Bluetooth", |env, _, class| {
        let bytes = env.byte_array_from_slice(chunk)?;
        env.call_static_method(
            class,
            "send",
            "(I[B)Z",
            &[JValue::Int(id), JValue::Object(&bytes)],
        )?
        .z()
    });
    match sent {
        Ok(true) => Ok(()),
        _ => Err(io::ErrorKind::BrokenPipe.into()),
    }
}

fn close(id: jint) {
    let _ = with_class("Bluetooth", |env, _, class| {
        env.call_static_method(class, "close", "(I)V", &[JValue::Int(id)])?
            .v()
    });
}

fn run(id: jint, incoming: finalhope_ble::Incoming, feeder: Arc<Feeder>, on_stream: &OnStream) {
    let writer = Chunks {
        size: chunk_size(id).unwrap_or(1),
        send: move |chunk: &[u8]| send(id, chunk),
    };
    on_stream(Stream {
        incoming,
        writer: Box::new(writer),
        close: Arc::new(move || {
            feeder.end();
            close(id);
        }),
        opened_by_us: false,
    });
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_finalhope_messenger_Bluetooth_opened(_: JNIEnv, _: JClass, id: jint) {
    let (feeder, incoming) = pipe(HANDSHAKE_LIMIT);
    let feeder = Arc::new(feeder);
    let on_stream = {
        let mut links = links();
        let Some(links) = links.as_mut() else {
            return;
        };
        links.feeders.insert(id, Arc::clone(&feeder));
        Arc::clone(&links.on_stream)
    };
    thread::spawn(move || run(id, incoming, feeder, &on_stream));
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_finalhope_messenger_Bluetooth_received(
    env: JNIEnv,
    _: JClass,
    id: jint,
    bytes: JByteArray,
) -> jboolean {
    let feeder = links()
        .as_ref()
        .and_then(|links| links.feeders.get(&id).cloned());
    match (feeder, env.convert_byte_array(&bytes)) {
        (Some(feeder), Ok(bytes)) => feeder.push(&bytes).into(),
        _ => JNI_FALSE,
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_finalhope_messenger_Bluetooth_ended(_: JNIEnv, _: JClass, id: jint) {
    let feeder = links().as_mut().and_then(|links| links.feeders.remove(&id));
    if let Some(feeder) = feeder {
        feeder.end();
    }
}
