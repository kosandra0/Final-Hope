//! Calls the app's Kotlin classes from any Rust thread.
#![allow(unsafe_code)]

use jni::{
    JNIEnv, JavaVM,
    errors::Result,
    objects::{JClass, JObject, JValue},
};

/// `work` gets the app context and the class `app.finalhope.messenger.<name>`.
pub fn with_class<T>(
    name: &str,
    work: impl FnOnce(&mut JNIEnv, &JObject, &JClass) -> Result<T>,
) -> Result<T> {
    let android = ndk_context::android_context();
    // SAFETY: the app runtime sets this pointer to the process's JavaVM, which
    // lives as long as the process.
    let vm = unsafe { JavaVM::from_raw(android.vm().cast()) }?;
    let mut env = vm.attach_current_thread()?;
    // SAFETY: the app runtime keeps a global reference to this context.
    // `JObject` does not release it.
    let context = unsafe { JObject::from_raw(android.context().cast()) };
    let result = env.with_local_frame(16, |env| {
        // Threads made by Rust cannot see app classes, so ask the app's own loader.
        let loader = env
            .call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
            .l()?;
        let name = env.new_string(format!("app.finalhope.messenger.{name}"))?;
        let class = env
            .call_method(
                &loader,
                "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;",
                &[JValue::Object(&name)],
            )?
            .l()?;
        work(env, &context, &JClass::from(class))
    });
    if env.exception_check().unwrap_or(false) {
        // A pending exception would crash the next Java call.
        let _ = env.exception_clear();
    }
    result
}
