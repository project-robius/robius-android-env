//! The implementation for UI toolkits that work with [ndk-context].
//!
//! This module works by accessing the [`AndroidContext`] state stored in [ndk-context],
//! which must be initialized by other crates (e.g., `android-activity`).
//! before this module uses those states.
//!
//! [ndk-context]: https://docs.rs/ndk-context/latest/ndk_context/
//! [`AndroidContext`]: https://docs.rs/ndk-context/latest/ndk_context/struct.AndroidContext.html

use std::{panic::catch_unwind, sync::{Mutex, PoisonError}};
use crate::{Error, JNIEnv, JObject, RawIntent, RawJob, ToolkitComponents};

// ndk-context hosts ship no components that hand intents or jobs to Rust, so nothing calls a handler.
// We only keep the keys, to turn away a second handler for the same action or job id.
static INTENT_ACTIONS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
static JOB_IDS: Mutex<Vec<i32>> = Mutex::new(Vec::new());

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

pub fn get_toolkit_components() -> Option<ToolkitComponents> {
    None
}

pub fn register_intent_handler(
    action: &'static str,
    _handler: impl Fn(RawIntent) + Send + Sync + 'static,
) -> bool {
    register_key(&INTENT_ACTIONS, action)
}

pub fn register_job_handler(job_id: i32, _handler: impl Fn(RawJob) + Send + Sync + 'static) -> bool {
    register_key(&JOB_IDS, job_id)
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
    crate::with_context(android_context.vm().cast(), android_context.context().cast(), null_error, f)
}

/// Adds `key` to `keys`, or returns false if it's already there.
fn register_key<K: PartialEq>(keys: &Mutex<Vec<K>>, key: K) -> bool {
    let mut keys = keys.lock().unwrap_or_else(PoisonError::into_inner);
    if keys.contains(&key) {
        return false;
    }
    keys.push(key);
    true
}
