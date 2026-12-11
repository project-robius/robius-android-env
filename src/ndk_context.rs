//! The implementation for UI toolkits that work with [ndk-context].
//!
//! This module works by accessing the [`AndroidContext`] state stored in [ndk-context],
//! which must be initialized by other crates (e.g., `android-activity`).
//! before this module uses those states.
//!
//! [ndk-context]: https://docs.rs/ndk-context/latest/ndk_context/
//! [`AndroidContext`]: https://docs.rs/ndk-context/latest/ndk_context/struct.AndroidContext.html

use std::{ffi::c_void, panic::catch_unwind, sync::{Mutex, PoisonError}};
use jni::objects::{AutoLocal, WeakRef};
use crate::{Error, JNIEnv, JObject, RawIntent, RawJob, ToolkitComponents};

const ACTIVITY_CLASS: &str = "android/app/Activity";

/// The Activity from `set_activity()`. It's a weak ref so that we never keep an old one in memory.
static ACTIVITY: Mutex<Option<WeakRef>> = Mutex::new(None);

// ndk-context hosts ship no components that hand intents or jobs to Rust, so nothing calls a handler.
// We only keep the keys, to turn away a second handler for the same action or job id.
static INTENT_ACTIONS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
static JOB_IDS: Mutex<Vec<i32>> = Mutex::new(Vec::new());

pub fn with_activity_inner<F, R>(f: F) -> crate::Result<R>
where
    F: for<'a, 'b, 'c, 'd> FnOnce(&'a mut JNIEnv<'b>, &'c JObject<'d>) -> R,
{
    with_ndk_context("activity", |env, context| {
        if let Some(activity) = current_activity(env)? {
            return Ok(f(env, &activity));
        }
        // ndk-context only promises a Context, so we can't assume that it's an Activity:
        // it is with `android-activity` 0.6.0, but 0.6.1 and later give it the Application.
        if env.is_instance_of(context, ACTIVITY_CLASS)? {
            return Ok(f(env, context));
        }
        Err(Error::NullPtr("activity"))
    })?
}

pub unsafe fn set_activity_inner(activity: *mut c_void) -> crate::Result<()> {
    if activity.is_null() {
        return Err(Error::NullPtr("activity"));
    }
    // SAFETY: the caller guarantees that this is a valid JNI reference.
    let activity = unsafe { JObject::from_raw(activity.cast()) };
    with_ndk_context("ndk-context", |env, _| {
        if !env.is_instance_of(&activity, ACTIVITY_CLASS)? {
            return Err(Error::WrongJValueType("android.app.Activity", "an object of another class"));
        }
        let activity = env.new_weak_ref(&activity)?.ok_or(Error::NullPtr("activity"))?;
        *ACTIVITY.lock().unwrap_or_else(PoisonError::into_inner) = Some(activity);
        Ok(())
    })?
}

/// Returns the Activity from `set_activity()`, or `None` if it wasn't set or has been destroyed.
fn current_activity<'local>(
    env: &mut JNIEnv<'local>,
) -> crate::Result<Option<AutoLocal<'local, JObject<'local>>>> {
    let activity = match &*ACTIVITY.lock().unwrap_or_else(PoisonError::into_inner) {
        Some(activity) => activity.upgrade_local(env)?,
        None => None,
    };
    let activity = match activity {
        Some(activity) => env.auto_local(activity),
        None => return Ok(None),
    };
    let is_destroyed = env.call_method(&activity, "isDestroyed", "()Z", &[])?.z()?;
    Ok(if is_destroyed { None } else { Some(activity) })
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
