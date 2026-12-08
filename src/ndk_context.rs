//! The implementation for UI toolkits that work with [ndk-context].
//!
//! This module works by accessing the [`AndroidContext`] state stored in [ndk-context],
//! which must be initialized by other crates (e.g., `android-activity`).
//! before this module uses those states.
//!
//! [ndk-context]: https://docs.rs/ndk-context/latest/ndk_context/
//! [`AndroidContext`]: https://docs.rs/ndk-context/latest/ndk_context/struct.AndroidContext.html

use std::{panic::catch_unwind, sync::{Mutex, PoisonError}};
use crate::{Error, IntentComponents, JavaVM, JNIEnv, JObject, RawIntent, RawJob};

type IntentHandler = Box<dyn Fn(RawIntent) + Send + Sync>;
type JobHandler = Box<dyn Fn(RawJob) + Send + Sync>;

// Nothing calls these, since ndk-context hosts ship no components that hand intents or jobs
// to Rust. We keep them so a second handler for the same action or job id is turned away.
static INTENT_HANDLERS: Mutex<Vec<(&'static str, IntentHandler)>> = Mutex::new(Vec::new());
static JOB_HANDLERS: Mutex<Vec<(i32, JobHandler)>> = Mutex::new(Vec::new());

pub fn with_activity_inner<F, R>(f: F) -> crate::Result<R>
where
    F: for<'a, 'b, 'c, 'd> FnOnce(&'a mut JNIEnv<'b>, &'c JObject<'d>) -> R,
{
    with_ndk_context("activity", f)
}

pub fn with_application_context_inner<F, R>(f: F) -> crate::Result<R>
where
    F: for<'a, 'b, 'c, 'd> FnOnce(&'a mut JNIEnv<'b>, &'c JObject<'d>) -> R,
{
    with_ndk_context("application context", |env, context| {
        crate::with_application_context_of(env, context, f)
    })?
}

pub fn intent_components() -> Option<IntentComponents> {
    None
}

pub fn register_intent_handler(
    action: &'static str,
    handler: impl Fn(RawIntent) + Send + Sync + 'static,
) -> bool {
    register_handler(&INTENT_HANDLERS, action, Box::new(handler))
}

pub fn register_job_handler(job_id: i32, handler: impl Fn(RawJob) + Send + Sync + 'static) -> bool {
    register_handler(&JOB_HANDLERS, job_id, Box::new(handler))
}

/// Runs `f` with the JNI env and ndk-context's context, or errors with `null_error` if there's none.
fn with_ndk_context<F, R>(null_error: &'static str, f: F) -> crate::Result<R>
where
    F: for<'a, 'b, 'c, 'd> FnOnce(&'a mut JNIEnv<'b>, &'c JObject<'d>) -> R,
{
    // ndk-context panics while its context isn't set,
    // which we turn into an error unless panics abort.
    let android_context = catch_unwind(ndk_context::android_context)
        .map_err(|_| Error::NullPtr(null_error))?;
    if android_context.context().is_null() {
        return Err(Error::NullPtr(null_error));
    }
    // SAFETY: we have no option but to trust the pointers from ndk-context.
    let (vm, context) = unsafe { (
        JavaVM::from_raw(android_context.vm().cast())?,
        JObject::from_raw(android_context.context().cast()),
    )};

    let mut env = vm.attach_current_thread_permanently()?;
    Ok(f(&mut env, &context))
}

/// Adds `handler` for `key`, or returns false if `key` already has one.
fn register_handler<K: PartialEq, H>(handlers: &Mutex<Vec<(K, H)>>, key: K, handler: H) -> bool {
    let mut handlers = handlers.lock().unwrap_or_else(PoisonError::into_inner);
    if handlers.iter().any(|(registered, _)| *registered == key) {
        return false;
    }
    handlers.push((key, handler));
    true
}
