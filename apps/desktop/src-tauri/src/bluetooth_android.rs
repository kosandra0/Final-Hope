//! Connects `Bluetooth.kt` (being found) and `BluetoothFinder.kt` (finding
//! others) to the core.
// Exported functions need `unsafe(no_mangle)`, so that Android finds them.
#![allow(unsafe_code)]

use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use finalhope_ble::{
    Chunks, Dialer, Feeder, INSTANCE_BYTES, Incoming, Name, OnStream, Problem, Radio, Running,
    Stream, address_at_end, pipe,
};
use jni::{
    JNIEnv,
    errors::Result as JniResult,
    objects::{JByteArray, JClass, JString, JValue},
    sys::{JNI_FALSE, jboolean, jint},
};

use crate::android::with_class;

const HANDSHAKE_LIMIT: Duration = Duration::from_secs(20);

/// Android has one Bluetooth service per app, so this is shared too.
static LINKS: Mutex<Option<Links>> = Mutex::new(None);

/// Who opened a link. Each has its own class in Kotlin, with its own numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Side {
    Them,
    Us,
}

impl Side {
    fn class(self) -> &'static str {
        match self {
            Self::Them => "Bluetooth",
            Self::Us => "BluetoothFinder",
        }
    }
}

type Id = (Side, jint);

struct Links {
    on_stream: OnStream,
    dialer: Arc<Dialer>,
    feeders: HashMap<Id, Arc<Feeder>>,
}

fn links() -> MutexGuard<'static, Option<Links>> {
    LINKS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Phone;

struct Active;

impl Radio for Phone {
    fn start(&self, on_stream: OnStream) -> Result<Arc<dyn Running>, Problem> {
        let mut instance = [0; INSTANCE_BYTES];
        getrandom::fill(&mut instance).map_err(|_| Problem::Failed)?;
        let dialer = Arc::new(Dialer::new(instance, true));
        let info = dialer.info();
        *links() = Some(Links {
            on_stream,
            dialer,
            feeders: HashMap::new(),
        });
        // From here on, dropping it cleans up whatever was started.
        let active = Arc::new(Active);
        let code = with_class("Bluetooth", |env, context, class| {
            let instance = env.byte_array_from_slice(&instance)?;
            let info = env.byte_array_from_slice(&info)?;
            env.call_static_method(
                class,
                "start",
                "(Landroid/content/Context;[B[B)I",
                &[
                    JValue::Object(context),
                    JValue::Object(&instance),
                    JValue::Object(&info),
                ],
            )?
            .i()
        });
        match problem(code) {
            None => {
                search();
                Ok(active)
            }
            Some(problem) => Err(problem),
        }
    }
}

/// What the person can do so that searching works. The numbers are explained in
/// `Bluetooth.needs`.
pub fn needs() -> Option<&'static str> {
    let code = with_class("Bluetooth", |env, context, class| {
        let context = [JValue::Object(context)];
        env.call_static_method(class, "needs", "(Landroid/content/Context;)I", &context)?
            .i()
    });
    match code {
        Ok(1) => Some("allow"),
        Ok(2) => Some("turn_on"),
        Ok(3) => Some("allow_location"),
        Ok(4) => Some("turn_on_location"),
        _ => None,
    }
}

/// Lets Android ask the person for the next thing that is needed.
pub fn fix() {
    let _ = with_class("Bluetooth", |env, context, class| {
        let context = [JValue::Object(context)];
        env.call_static_method(class, "fix", "(Landroid/content/Context;)V", &context)?
            .v()
    });
}

impl Running for Active {
    fn problem(&self) -> Option<Problem> {
        let problem = problem(with_class("Bluetooth", |env, _, class| {
            env.call_static_method(class, "problem", "()I", &[])?.i()
        }));
        if problem.is_none() {
            search();
        }
        problem
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        for side in [Side::Us, Side::Them] {
            let _ = with_class(side.class(), |env, _, class| {
                env.call_static_method(class, "stop", "()V", &[])?.v()
            });
        }
        *links() = None;
    }
}

/// Looks for other devices, if this is the time for it and Android allows it.
fn search() {
    let wanted = dialer().is_some_and(|dialer| dialer.searches());
    let _ = with_class(Side::Us.class(), |env, context, class| {
        if !wanted {
            return env.call_static_method(class, "pause", "()V", &[])?.v();
        }
        let context = [JValue::Object(context)];
        env.call_static_method(class, "search", "(Landroid/content/Context;)V", &context)?
            .v()
    });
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

fn chunk_size((side, id): Id) -> JniResult<usize> {
    let size = with_class(side.class(), |env, _, class| {
        env.call_static_method(class, "chunkSize", "(I)I", &[JValue::Int(id)])?
            .i()
    })?;
    Ok(usize::try_from(size).unwrap_or(1))
}

fn send((side, id): Id, chunk: &[u8], confirm: bool) -> io::Result<()> {
    let sent = with_class(side.class(), |env, _, class| {
        let bytes = env.byte_array_from_slice(chunk)?;
        env.call_static_method(
            class,
            "send",
            "(I[BZ)Z",
            &[
                JValue::Int(id),
                JValue::Object(&bytes),
                JValue::Bool(confirm.into()),
            ],
        )?
        .z()
    });
    match sent {
        Ok(true) => Ok(()),
        _ => Err(io::ErrorKind::BrokenPipe.into()),
    }
}

fn close((side, id): Id) {
    let _ = with_class(side.class(), |env, _, class| {
        env.call_static_method(class, "close", "(I)V", &[JValue::Int(id)])?
            .v()
    });
}

/// Gives the bytes that arrive on a link a place to go.
fn add(id: Id) -> Option<(Arc<Feeder>, Incoming, OnStream)> {
    let (feeder, incoming) = pipe(HANDSHAKE_LIMIT);
    let feeder = Arc::new(feeder);
    let mut links = links();
    let links = links.as_mut()?;
    links.feeders.insert(id, Arc::clone(&feeder));
    Some((feeder, incoming, Arc::clone(&links.on_stream)))
}

fn run(id: Id, incoming: Incoming, feeder: Arc<Feeder>, on_stream: &OnStream) {
    let writer = Chunks {
        size: chunk_size(id).unwrap_or(1),
        send: move |chunk: &[u8], confirm| send(id, chunk, confirm),
    };
    on_stream(Stream {
        incoming,
        writer: Box::new(writer),
        close: Arc::new(move || {
            feeder.end();
            close(id);
        }),
        opened_by_us: id.0 == Side::Us,
    });
}

fn received(env: &JNIEnv, id: Id, bytes: &JByteArray) -> jboolean {
    let feeder = links()
        .as_ref()
        .and_then(|links| links.feeders.get(&id).cloned());
    match (feeder, env.convert_byte_array(bytes)) {
        (Some(feeder), Ok(bytes)) => feeder.push(&bytes).into(),
        _ => JNI_FALSE,
    }
}

fn ended(id: Id) {
    let feeder = links().as_mut().and_then(|links| links.feeders.remove(&id));
    if let Some(feeder) = feeder {
        feeder.end();
    }
}

/// What a device is known by: its number, if it gave one, and its address.
fn names(env: &mut JNIEnv, number: &JByteArray, address: &JString) -> Vec<Name> {
    let number = env
        .convert_byte_array(number)
        .ok()
        .and_then(|bytes| bytes.try_into().ok());
    let address = env.get_string(address).map(String::from).ok();
    let address = address.and_then(|text| address_at_end(&text));
    let number = number.map(Name::Number);
    number
        .into_iter()
        .chain(address.map(Name::Address))
        .collect()
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_finalhope_messenger_Bluetooth_opened(
    mut env: JNIEnv,
    _: JClass,
    id: jint,
    caller: JByteArray,
    address: JString,
) {
    let id = (Side::Them, id);
    let by = names(&mut env, &caller, &address);
    let Some((feeder, incoming, on_stream)) = add(id) else {
        return;
    };
    let Some(dialer) = dialer() else {
        return;
    };
    thread::spawn(move || {
        dialer.called(&by);
        run(id, incoming, feeder, &on_stream);
        dialer.call_ended(&by);
    });
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_finalhope_messenger_Bluetooth_received(
    env: JNIEnv,
    _: JClass,
    id: jint,
    bytes: JByteArray,
) -> jboolean {
    received(&env, (Side::Them, id), &bytes)
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_finalhope_messenger_Bluetooth_ended(_: JNIEnv, _: JClass, id: jint) {
    ended((Side::Them, id));
}

/// Connects to a found device and runs the link until it ends.
fn dial(number: &[u8], address: &str, own: &[u8]) {
    let dialled = with_class(Side::Us.class(), |env, context, class| {
        let number = env.byte_array_from_slice(number)?;
        let address = env.new_string(address)?;
        let own = env.byte_array_from_slice(own)?;
        env.call_static_method(
            class,
            "dial",
            "(Landroid/content/Context;[BLjava/lang/String;[B)I",
            &[
                JValue::Object(context),
                JValue::Object(&number),
                JValue::Object(&address),
                JValue::Object(&own),
            ],
        )?
        .i()
    });
    let Ok(link @ 1..) = dialled else {
        return;
    };
    let id = (Side::Us, link);
    // Bytes can arrive as soon as the link is open, so be ready before that.
    if let Some((feeder, incoming, on_stream)) = add(id) {
        let listening = with_class(Side::Us.class(), |env, _, class| {
            env.call_static_method(class, "listen", "(I)Z", &[JValue::Int(link)])?
                .z()
        });
        if matches!(listening, Ok(true)) {
            run(id, incoming, feeder, &on_stream);
        }
    }
    close(id);
}

fn dialer() -> Option<Arc<Dialer>> {
    links().as_ref().map(|links| Arc::clone(&links.dialer))
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_finalhope_messenger_BluetoothFinder_found(
    mut env: JNIEnv,
    _: JClass,
    number: JByteArray,
    address: JString,
) {
    let (Some(dialer), Some(name)) = (
        dialer(),
        names(&mut env, &number, &address).first().copied(),
    ) else {
        return;
    };
    let (Ok(number), Ok(address)) = (
        env.convert_byte_array(&number),
        env.get_string(&address).map(String::from),
    ) else {
        return;
    };
    if dialer.claim(name) {
        thread::spawn(move || {
            let began = Instant::now();
            dial(&number, &address, &dialer.own());
            dialer.finished(name, began.elapsed());
        });
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_finalhope_messenger_BluetoothFinder_accepts(
    mut env: JNIEnv,
    _: JClass,
    number: JByteArray,
    address: JString,
    info: JByteArray,
) -> jboolean {
    let name = names(&mut env, &number, &address).first().copied();
    match (dialer(), name, env.convert_byte_array(&info)) {
        (Some(dialer), Some(name), Ok(info)) => dialer.accepts(name, &info).into(),
        _ => JNI_FALSE,
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_finalhope_messenger_BluetoothFinder_received(
    env: JNIEnv,
    _: JClass,
    id: jint,
    bytes: JByteArray,
) -> jboolean {
    received(&env, (Side::Us, id), &bytes)
}

#[unsafe(no_mangle)]
extern "system" fn Java_app_finalhope_messenger_BluetoothFinder_ended(
    _: JNIEnv,
    _: JClass,
    id: jint,
) {
    ended((Side::Us, id));
}
